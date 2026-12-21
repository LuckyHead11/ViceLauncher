using System;
using System.Collections.Generic;
using System.Collections.ObjectModel;
using System.ComponentModel;
using System.Diagnostics;
using System.IO;
using System.Linq;
using System.Runtime.InteropServices;
using System.Text;
using System.Threading;
using System.Threading.Tasks;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;
using System.Windows.Controls.Primitives;
using System.Windows.Input;
using System.Windows.Media;
using System.Windows.Media.Animation;
using System.Windows.Media.Imaging;
using System.Windows.Threading;
using ViceLauncher.Controls;
using ViceLauncher.Model;
using ViceLauncher.Services;

namespace ViceLauncher;

public partial class MainWindow : Window
{
    private readonly Settings _settings = PortStore.LoadSettings();
    private readonly ObservableCollection<PortRow> _rows = new();
    private readonly ObservableCollection<PortRow> _visible = new();
    private string _filter = "all";
    private bool _uiReady;
    private readonly Dictionary<RadioButton, double> _tabBarWidths = new();
    private RadioButton? _selectAnimatingTab;
    private readonly StringBuilder _log = new();
    private readonly List<FlagOption> _flags = new();
    private readonly DispatcherTimer _checkTimer = new() { Interval = TimeSpan.FromHours(1) };
    private readonly DispatcherTimer _clockTimer = new() { Interval = TimeSpan.FromSeconds(30) };
    private readonly DispatcherTimer _logTimer = new() { Interval = TimeSpan.FromMilliseconds(120) };

    private Rig _rig = Rig.Unknown;
    private GameFolderScan? _scan;
    private Notifier? _notifier;
    private bool _reallyClosing;
    private AppRelease? _appRelease;

    private Dictionary<string, string> _options = new();
    private Effort? _effort;
    private PortRow? _row;
    private Recipe? _recipe;
    private PortState _state = new();
    private CancellationTokenSource? _installCts;
    private CancellationTokenSource? _runCts;
    private SessionRecorder? _session;
    private List<SessionReport> _sessions = new();
    private string? _sessionSelected;
    private string? _sessionPort;
    private int _sessionRange;          // days back, 0 = all time
    private string _sessionSort = "new"; // new, avg, low, long
    private bool _sessionFilterReady;
    private bool _sessionFilterBusy;
    /// <summary>True while the list shows a message instead of cards: one column, not three.</summary>
    private bool _sessionGridFixed;
    /// <summary>The report's per-metric graphs, so a resize can re-flow them.</summary>
    private UniformGrid? _metricGrid;
    private bool _busy;
    private bool _running;
    private bool _autoMinimised;
    private ComboBox? _versionCombo;
    private bool _fillingVersions;
    private bool _restoring;
    private string? _installingId;
    private string? _uninstallingId;
    private bool _suppressAutoUpdate;
    private InstallProgress? _installProgress;
    private bool _installActive;
    private readonly DispatcherTimer _activityTimer = new() { Interval = TimeSpan.FromMilliseconds(500) };
    private readonly Dictionary<int, ActivityRowUi> _activityUi = new();
    private bool _activityRenderQueued;
    private bool _activityExpanded;
    private Effort? _launchOwner;
    private System.Diagnostics.Process? _currentProcess;
    private bool _portsChecking;
    private int _portsLoadGen;
    private int _portsChecked;
    private int _portsOutdated;
    private int _portsUnknown;
    private bool _appChecked;
    private bool _appOutdated;
    private string? _listNote;
    private string _playError = "";
    private bool _detailNarrow;
    private bool _showIncompatible;
    private string? _recipeError;
    private bool _autoUpdating;
    private bool _queueRunning;
    private ActivityHandle? _portsActivity;
    private ConsoleWindow? _console;
    private SettingsWindow? _settingsPage;
    private PortRow? _playRow;
    private BoardHistory? _history;
    private IReadOnlyList<BoardTrend> _trends = Array.Empty<BoardTrend>();
    private DateTime _historyAt;
    private bool _historyFetching;
    private bool _festive;
    private bool _festiveSeason;
    private ImageSource? _normalWindowIcon;

    private ProgressBar? _bar;
    private TextBlock? _phaseText;
    private DispatcherTimer? _shaderTimer;
    private DateTime _shaderStart;
    private string? _shaderLine;
    private bool _shaderPrepRunning;
    private CancellationTokenSource? _shaderCts;
    private ActivityHandle? _shaderActivity;
    private Button? _primary;
    private Button? _cancel;
    private Button? _uninstall;
    private TextBox? _logBox;

    /// <summary>The card's live line: who is in this port right now.</summary>
    private TextBlock? _live;

    /// <summary>Ports this launcher no longer supports. They are never removed from a PC.</summary>
    private static readonly (string Id, string Name)[] RetiredPorts =
    {
        ("belobug-amd", "Belobug VIctory (AMD)")
    };
    private Button? _logToggle;
    private Button? _copyLog;
    private bool _logVisible;
    private StackPanel? _optionsHost;
    private TextBlock? _securityText;
    private string _sortKey = "fit";
    private bool _sortDesc = true;

    public MainWindow()
    {
        InitializeComponent();
        _normalWindowIcon = Icon;
        DetailScroll.SizeChanged += (_, e) =>
        {
            var narrow = e.NewSize.Width > 0 && e.NewSize.Width < 820;
            if (narrow != _detailNarrow && _effort is not null && !_busy)
            {
                _detailNarrow = narrow;
                BuildDetail();
            }
        };
        PortList.ItemsSource = _visible;
        // The first filter chip raises Checked while InitializeComponent is still setting fields.
        _uiReady = true;
        UpdateSortHeads();
        SelectTab(_settings.StartTab == "ports" ? "ports" : "play");
        foreach (var tab in TabButtons()) _tabBarWidths[tab] = tab.IsChecked == true ? 44 : 26;
        Loaded += (_, _) => ApplyInitialTabBars();
        ApplyCachedPlay();

        ApplyTheme(_settings.Theme);
        ApplyMotion();

        SourceInitialized += (_, _) => ApplyWindowTheme();
        Activated += (_, _) => FollowSystemTheme();
        _logTimer.Tick += (_, _) => { _logTimer.Stop(); RefreshLogBox(); };
        _activityTimer.Tick += (_, _) => RenderActivity();
        ActivityCenter.Shared.Changed += OnActivityChanged;
        _checkTimer.Tick += async (_, _) => await LoadPortsAsync(true, notify: true);
        _clockTimer.Tick += (_, _) => { UpdateCheckText(); RefreshFestiveDay(); };

        GamePad.ConnectionChanged += OnPadStateChanged;
        GamePad.InUseChanged += OnPadStateChanged;
        SessionsPage.SizeChanged += (_, _) => UpdateSessionColumns();
        Closed += (_, _) =>
        {
            GamePad.ConnectionChanged -= OnPadStateChanged;
            GamePad.InUseChanged -= OnPadStateChanged;
            ActivityCenter.Shared.Changed -= OnActivityChanged;
            _activityTimer.Stop();
        };
        RefreshPadBar();

        Closing += (_, e) =>
        {
            if (_settings.KeepInTray && !_reallyClosing)
            {
                e.Cancel = true;
                Hide();
                EnsureTray(announce: true);
                return;
            }

            OnClosingCleanup();
            _notifier?.Dispose();
            _notifier = null;
        };

        if (_settings.KeepInTray) EnsureTray(announce: false);

        Loaded += async (_, _) =>
        {
            ApplyMcp();
            var startup = Stopwatch.StartNew();
            // Housekeeping that must not delay the port list.
            _ = Task.Run(DesktopShortcuts.RepairExisting);
            await Task.Run(() => { _rig = SystemInfo.Detect(_settings.GpuAdapter); });
            DebugLog.Write("system", _rig.GpuName + " · " + _rig.VramGb + " GB VRAM · " + _rig.Cpu
                                      + " · " + _rig.RamGb + " GB RAM · " + _rig.Os);

            // The shipped or cached runner list is already in use; freshening it is for the next
            // start, so it runs in the background instead of holding the first paint.
            _ = Task.Run(async () =>
            {
                try
                {
                    using var cts = new System.Threading.CancellationTokenSource(TimeSpan.FromSeconds(8));
                    await RunnerCatalog.RefreshAsync(cts.Token);
                }
                catch
                {
                    // keep the list already loaded
                }
            });

            DebugLog.Write("startup", $"rig ready at {startup.ElapsedMilliseconds} ms");
            ApplyCheckTimer();
            _clockTimer.Start();
            TrackerText.Text = "";
            if (LegacyPorts.HideOldOnce(_settings)) PortStore.SaveSettings(_settings);
            if (!_settings.PortwatchMigrationDone)
            {
                if (!LegacyPorts.NeedsPrompt(_settings))
                {
                    LegacyPorts.MarkFresh(_settings);
                }
                else
                {
                    var choice = Dialog.Show(this, "Build Watch is shutting down",
                        "Build Watch is shutting down, meaning we won't have the same ports list as we usually do. Choose how to continue.",
                        "PortWatch uses new port folders for some builds. After switching, move your saves to the new port with the Save manager.",
                        new DialogChoice("Keep all of my old ports and enable PortWatch in the settings", "all", Primary: true),
                        new DialogChoice("Keep my downloaded ports, and use PortWatch now", "installed"));
                    if (choice == "all" || choice == "installed")
                    {
                        try
                        {
                            LegacyPorts.ApplyChoice(_settings, choice == "all");
                        }
                        catch (Exception ex)
                        {
                            DebugLog.Write("portwatch", "migration snapshot failed: " + ex.Message);
                            _settings.PortwatchMigrationDone = true;
                            PortStore.SaveSettings(_settings);
                        }
                    }
                    // Closing or Escape cancels the migration; it is offered again next start.
                }
            }
            // Cached rows first: the list is on screen before any network call. The fresh check
            // then runs behind it, instead of holding the first paint for ten seconds.
            var hadCache = PortWatchClient.HasCache;
            await LoadPortsAsync(false, notify: true, cacheOnly: hadCache);
            if (hadCache && _settings.CheckOnStart)
            {
                _ = Dispatcher.InvokeAsync(async () =>
                {
                    await Task.Delay(1500);
                    if (_busy || _running) return;
                    await LoadPortsAsync(true, notify: false);
                    ApplyCheckTimer();
                });
            }
            DebugLog.Write("startup", $"ports ready at {startup.ElapsedMilliseconds} ms");
            ShowPendingUpdateNotes();

            // Scan after the list, not before: the summary line is cosmetic and the game tree can
            // take seconds on a spinning disk.
            if (!string.IsNullOrWhiteSpace(_settings.GameFolder))
            {
                var folder = _settings.GameFolder!;
                _scan = await Task.Run(() => SystemInfo.Scan(folder));
                if (!_busy && !_running) BuildDetail();
                DebugLog.Write("startup", $"game scan done at {startup.ElapsedMilliseconds} ms");
            }
        };
    }

    private void EnsureTray(bool announce)
    {
        if (_notifier is null)
        {
            _notifier = new Notifier(
                OpenFromTray,
                () => _ = LoadPortsAsync(true, notify: true),
                () => _ = UpdateAllFromTrayAsync(),
                ExitFromTray);
        }

        if (announce)
            _notifier.Notify("ViceLauncher is still running",
                "Updates keep checking in the background. Open it from this icon, or choose Exit.");
    }

    private void OpenFromTray() => Dispatcher.Invoke(() =>
    {
        Show();
        WindowState = WindowState.Normal;
        Activate();
    });

    private void ExitFromTray() => Dispatcher.Invoke(() =>
    {
        _reallyClosing = true;
        Close();
    });

    private async Task UpdateAllFromTrayAsync()
    {
        await LoadPortsAsync(true, notify: false);
        await AutoUpdatePortsAsync();
    }

    private void ApplyCheckTimer()
    {
        _checkTimer.Stop();
        if (_settings.CheckIntervalMinutes <= 0) return;

        _checkTimer.Interval = TimeSpan.FromMinutes(Math.Max(5, _settings.CheckIntervalMinutes));
        _checkTimer.Start();
    }

    // ---------------------------------------------------------------- tracker

    private async Task LoadPortsAsync(bool force, bool notify, bool cacheOnly = false)
    {
        var gen = ++_portsLoadGen;
        if (_effort is null && _rows.Count == 0)
        {
            _listNote = force ? "Checking PortWatch\u2026" : "Loading ports\u2026";
            BuildDetail();
        }

        ShowCheck(true, force ? "Checking PortWatch\u2026" : "Loading\u2026");
        var activity = ActivityCenter.Shared.Start(force ? "Refreshing ports" : "Loading ports",
            force ? "Reading PortWatch's port list\u2026" : "Reading the port list\u2026");
        _portsActivity = activity;
        bool superseded() => gen != _portsLoadGen;
        try
        {
            ActivityCenter.Shared.Update(activity, null, "Reading PortWatch\u2026");
            var result = await PortWatchClient.LoadAsync(force, default, cacheOnly);
            if (superseded()) return;
            _playError = result.Top.Count == 0 && !string.IsNullOrWhiteSpace(result.Error) ? result.Error! : "";
            var candidates = new List<Effort>();
            candidates.AddRange(result.Top);

            // Every old Build Watch port stays listed; PortWatch rows already in candidates take
            // priority by id or repository. Then the old migration snapshot, then runners/users.
            var extras = new List<Effort>();
            extras.AddRange(LegacyPorts.BuildWatchSnapshot());
            extras.AddRange(LegacyPorts.Load(_settings));
            if (extras.Count > 0)
            {
                var ids = new HashSet<string>(candidates.Select(e => e.Id), StringComparer.OrdinalIgnoreCase);
                var repos = new HashSet<string>(
                    candidates.Select(e => PortWatchClient.RepoKey(e.Repo)).Where(k => k.Length > 0),
                    StringComparer.OrdinalIgnoreCase);
                foreach (var extra in extras)
                {
                    if (ids.Contains(extra.Id)) continue;
                    var key = PortWatchClient.RepoKey(extra.Repo);
                    if (key.Length > 0 && repos.Contains(key)) continue;
                    extra.Legacy = true;
                    extra.FromPortwatch = false;
                    candidates.Add(extra);
                    ids.Add(extra.Id);
                    if (key.Length > 0) repos.Add(key);
                }
            }

            // Every shipped or user runner stays a first-class port row, merged by id/repo.
            RunnerCatalog.MergeInto(candidates);

            // A port this launcher dropped is still listed when it is installed, so the warning
            // gets seen. Nothing is deleted: the folder is the user's.
            foreach (var retired in RetiredPorts.Where(r => PortStore.PortExists(_settings, r.Id)))
            {
                if (candidates.Any(e => string.Equals(e.Id, retired.Id, StringComparison.OrdinalIgnoreCase)))
                    continue;
                candidates.Add(new Effort { Id = retired.Id, Name = retired.Name, Retired = true });
            }

            // The board's own numbers: how many reviews each port has, and whether it moved since
            // yesterday. One call, and a failure costs only the reviews column.
            ActivityCenter.Shared.Update(activity, null, "Reading the Vice Board\u2026");
            var snapshot = await BoardClient.BoardAsync(_settings);
            if (superseded()) return;
            if (snapshot is not null)
            {
                var byId = snapshot.Ports.ToDictionary(p => p.Id, p => p, StringComparer.OrdinalIgnoreCase);
                foreach (var effort in candidates)
                    if (byId.TryGetValue(effort.Id, out var row))
                    {
                        effort.BoardReviews = row.Reviews;
                        effort.BoardVerdict = row.Verdict ?? 0;
                    }

                // A day the board could not be read is not written down: the arrow keeps comparing
                // with the last day that was.
                DailyTrend.Apply(candidates);
            }

            // GitHub star counts, cached for a day; failures and non-GitHub forges do not fail the list.
            ActivityCenter.Shared.Update(activity, null, "Reading repository stars\u2026");
            await StarCounts.ApplyAsync(candidates);
            if (superseded()) return;

            foreach (var effort in candidates)
            {
                if (!effort.FromPortwatch && !effort.Retired && !RunnerCatalog.IsUserEntry(effort.Id))
                    effort.MarkBuildWatchOnly();
                var recipe = RecipeStore.TryLoad(effort.Id);
                effort.Vram = recipe?.Vram ?? 0;
                if (recipe is { LinuxBadge: true })
                {
                    effort.LinuxBadge = true;
                    if (recipe.LinuxFit > 0) effort.LinuxFit = recipe.LinuxFit;
                }
                effort.Fit = Score.Fit(effort, _rig);
            }

            if (!OperatingSystem.IsWindows())
            {
                foreach (var effort in candidates)
                {
                    var floor = Score.NativeLinuxFit(effort, _rig);
                    if (floor is not null) effort.Fit = Math.Max(effort.Fit, floor.Value);
                }
            }

            // A link the user chose applies to every row, not only the one on screen: update
            // checks and the card read the same value.
            foreach (var effort in candidates)
                if (_settings.RepoOverrides.TryGetValue(effort.Id, out var chosen)
                    && !string.IsNullOrWhiteSpace(chosen))
                    effort.Repo = chosen;

            candidates = LegacyPorts.FilterOutdatedBuildWatch(_settings, candidates);
            var ordered = candidates
                .OrderByDescending(e => e.Fit)
                .ThenByDescending(e => e.Percent)
                .ToList();
            // The gold outline marks the furthest-along port that runs on this PC, and only one
            // with a repository: a hosted build with no link cannot be installed or looked at.
            var best = Score.FurthestAlong(ordered, _rig, OperatingSystem.IsWindows());
            for (var i = 0; i < ordered.Count; i++) ordered[i].Rank = i + 1;

            var selectedId = (_effort?.Id) ?? _settings.SelectedPort;
            _restoring = true;
            try
            {
                _rows.Clear();
                for (var i = 0; i < ordered.Count; i++)
                {
                    var row = new PortRow(ordered[i], PortStore.LoadState(_settings, ordered[i].Id), ReferenceEquals(ordered[i], best));
                    // A refresh during a run must not put the row back to looking idle.
                    row.SetRunning(_launchOwner is not null &&
                                   string.Equals(_launchOwner.Id, ordered[i].Id, StringComparison.OrdinalIgnoreCase));
                    // Nor may a refresh drop the install bar that is still moving.
                    if (_installActive && string.Equals(_installingId, ordered[i].Id, StringComparison.OrdinalIgnoreCase))
                        row.SetInstallProgress(true, _installProgress?.Percent ?? 0,
                                               _installProgress?.Percent is null, _installProgress?.Detail ?? "");
                    _rows.Add(row);
                }
            }
            finally
            {
                _restoring = false;
            }

            ApplySort();
            LoadPortSizes();

            // A port whose repository disappeared is marked, not removed. Runs in the background,
            // and a result is cached for a day. A mirror, a hosted file or a manual build is not
            // judged by a dead GitHub link.
            var checkable = new List<Effort>();
            foreach (var effort in ordered)
            {
                try
                {
                    var recipe = RecipeStore.Load(effort.Id);
                    if (!string.IsNullOrWhiteSpace(recipe.Homepage)
                        || !string.IsNullOrWhiteSpace(recipe.Clone)
                        || string.Equals(recipe.Source.Type, "url", StringComparison.OrdinalIgnoreCase))
                        continue;
                    checkable.Add(effort);
                }
                catch
                {
                    // a recipe that cannot be read has no repository to judge
                }
            }

            // A cached "gone" from before the recipe gained a mirror must not stick.
            foreach (var effort in ordered)
            {
                try
                {
                    var recipe = RecipeStore.Load(effort.Id);
                    if (!string.IsNullOrWhiteSpace(recipe.Homepage) || !string.IsNullOrWhiteSpace(recipe.Clone)
                        || string.Equals(recipe.Source.Type, "url", StringComparison.OrdinalIgnoreCase))
                        effort.RepoGone = false;
                }
                catch
                {
                }
            }

            _ = RepoCheck.CheckAsync(checkable, effort =>
            {
                // A recipe with a mirror or a hosted file is not judged by a dead GitHub link.
                try
                {
                    var recipe = RecipeStore.Load(effort.Id);
                    if (!string.IsNullOrWhiteSpace(recipe.Homepage) || !string.IsNullOrWhiteSpace(recipe.Clone)
                        || string.Equals(recipe.Source.Type, "url", StringComparison.OrdinalIgnoreCase))
                        return;
                }
                catch
                {
                    return;
                }

                var checkedRow = _rows.FirstOrDefault(r =>
                    string.Equals(r.Effort.Id, effort.Id, StringComparison.OrdinalIgnoreCase));
                checkedRow?.SetRepoGone();
                if (string.Equals(_effort?.Id, effort.Id, StringComparison.Ordinal))
                    BuildDetail();
            });

            PortCountText.Text = Count(ordered.Count, "port");

            var now = result.FetchedAt ?? DateTime.UtcNow;
            _listNote = ordered.Count > 0 ? null : "Nothing to list — PortWatch could not be read. Press Refresh.";
            var trouble = result.Error;
            DebugLog.Write("portwatch", (result.Offline ? "offline" : "online")
                                      + " · " + ordered.Count + " listed"
                                      + (string.IsNullOrWhiteSpace(trouble) ? "" : " · " + trouble));
            _settings.LastCheckUtc = now.ToString("o");
            var fresh = DetectNewPorts(ordered);
            PortStore.SaveSettings(_settings);

            TrackerText.Text = result.Offline
                ? (result.BuiltIn ? "offline · built-in list" : $"offline · last data {Ago(now)}")
                : $"checked {Ago(now)}";
            TrackerText.ToolTip = result.Offline
                ? $"Could not reach PortWatch: {result.Error}" +
                  (result.BuiltIn ? " — the ports below shipped with this version and may be older." : "")
                : null;

            StatusText.Text = result.Top.Count == 0 && !string.IsNullOrWhiteSpace(result.Error)
                ? $"Could not read PortWatch: {result.Error}"
                : result.BuiltIn
                    ? $"Could not reach PortWatch; showing the {ordered.Count} ports that ship with this version."
                    : $"{ordered.Count} PortWatch ports · best for your rig: {ordered.FirstOrDefault()?.Name ?? "none"}";

            var pick = _rows.FirstOrDefault(r => r.Effort.Id == selectedId) ?? _rows.FirstOrDefault();
            if (pick is not null)
            {
                PortList.SelectedItem = pick;

                // The list may already hold this row as selected (the fill selected it while the
                // guard was on), in which case no event arrives and the card would stay stale.
                if (!ReferenceEquals(_effort, pick.Effort)) LoadPort(pick);
            }
            else
            {
                _effort = null;
                _recipe = null;
                BuildDetail();
            }

            ActivityCenter.Shared.Complete(activity, ordered.Count + " ports listed");
            if (ReferenceEquals(_portsActivity, activity)) _portsActivity = null;
            await CheckPortUpdatesAsync();
            if (superseded()) return;
            await CheckAppUpdateAsync();
            if (superseded()) return;

            // A port's fit can be recomputed while those checks run; sort once more so the rail
            // always reads in the order its numbers say it does.
            ApplySort();

            if (notify) NotifyNewPorts(fresh);
        }
        catch (Exception ex)
        {
            if (superseded())
            {
                ActivityCenter.Shared.Cancel(activity, "Superseded");
                return;
            }
            ActivityCenter.Shared.Fail(activity, ex.Message);
            if (ReferenceEquals(_portsActivity, activity)) _portsActivity = null;
            StatusText.Text = "PortWatch failed: " + ex.Message;
            if (_rows.Count == 0) _playError = ex.Message;
            _listNote = "Nothing to list \u2014 PortWatch could not be read. Press Refresh.";
            if (_effort is null) BuildDetail();
            if (IsLoaded) RefreshPlay();
        }
        finally
        {
            if (superseded())
            {
                ActivityCenter.Shared.Cancel(activity, "Superseded");
            }
            else
            {
                if (_portsActivity is not null)
                {
                    ActivityCenter.Shared.Complete(_portsActivity, "Port list loaded");
                    _portsActivity = null;
                }
                ShowCheck(false, null);
            }
        }
    }

    private void Sort_Click(object sender, RoutedEventArgs e)
    {
        if (sender is not Button { Tag: string key }) return;

        if (_sortKey == key)
        {
            _sortDesc = !_sortDesc;
        }
        else
        {
            _sortKey = key;
            _sortDesc = true;
        }

        ApplySort();
        DebugLog.Write("app", "sorted ports by " + _sortKey + (_sortDesc ? " desc" : " asc"));
    }

    private void ApplySort()
    {
        var selected = PortList.SelectedItem as PortRow;

        Comparison<PortRow> compare = _sortKey switch
        {
            "speed" => (a, b) => a.Effort.Fps.CompareTo(b.Effort.Fps),
            "graphics" => (a, b) => a.Effort.Render.CompareTo(b.Effort.Render),
            "progress" => (a, b) => a.Effort.Percent.CompareTo(b.Effort.Percent),
            "reviews" => (a, b) =>
            {
                var verdict = a.Effort.BoardVerdict.CompareTo(b.Effort.BoardVerdict);
                return verdict != 0 ? verdict : a.Effort.BoardReviews.CompareTo(b.Effort.BoardReviews);
            },
            _ => (a, b) => a.Effort.Fit.CompareTo(b.Effort.Fit)
        };

        var items = _rows.ToList();
        items.Sort((a, b) => _sortDesc ? compare(b, a) : compare(a, b));

        _restoring = true;
        try
        {
            for (var i = 0; i < items.Count; i++)
            {
                var from = _rows.IndexOf(items[i]);
                if (from != i) _rows.Move(from, i);
                items[i].SetRank(i + 1);
            }
        }
        finally
        {
            _restoring = false;
        }

        if (selected is not null)
        {
            PortList.SelectedItem = selected;
            if (!ReferenceEquals(_effort, selected.Effort)) LoadPort(selected);
        }

        UpdateSortHeads();
        RefreshVisible();
    }

    /// <summary>The search box and the quick filters narrow the board; nothing is removed from it.</summary>
    private bool MatchesFilter(PortRow row)
    {
        var text = SearchBox?.Text?.Trim() ?? "";
        if (text.Length > 0)
        {
            var hit = row.Name.Contains(text, StringComparison.OrdinalIgnoreCase)
                      || (row.Effort.Repo ?? "").Contains(text, StringComparison.OrdinalIgnoreCase)
                      || row.Effort.Id.Contains(text, StringComparison.OrdinalIgnoreCase);
            if (!hit) return false;
        }

        if (!_showIncompatible && !row.IsInstalled && Score.WrongVendor(row.Effort, _rig)) return false;

        return _filter switch
        {
            "installed" => row.IsInstalled,
            "update" => row.NeedsUpdate,
            "custom" => RunnerCatalog.IsUserEntry(row.Effort.Id),
            _ => true
        };
    }

    private void Incompat_Changed(object sender, RoutedEventArgs e)
    {
        if (!_uiReady) return;
        _showIncompatible = IncompatCheck.IsChecked == true;
        RefreshVisible();
    }

    private void RefreshVisible()
    {        if (!_uiReady) return;

        var show = _rows.Where(MatchesFilter).ToList();
        var keep = PortList.SelectedItem as PortRow;

        _restoring = true;
        try
        {
            _visible.Clear();
            foreach (var row in show) _visible.Add(row);
        }
        finally
        {
            _restoring = false;
        }

        if (keep is not null && show.Contains(keep)) PortList.SelectedItem = keep;
        else if (show.Count > 0)
        {
            PortList.SelectedItem = show[0];
            if (!ReferenceEquals(_effort, show[0].Effort)) LoadPort(show[0]);
        }
        else
        {
            PortList.SelectedItem = null;
            _row = null;
            _effort = null;
            _recipe = null;
            BuildDetail();
        }
        FilterNote.Text = show.Count == _rows.Count ? "" : $"{show.Count} of {_rows.Count}";
        if (IsLoaded) RefreshPlay();
    }

    private void Search_Changed(object sender, TextChangedEventArgs e)
    {
        SearchHint.Visibility = string.IsNullOrEmpty(SearchBox.Text) ? Visibility.Visible : Visibility.Collapsed;
        RefreshVisible();
    }

    private void Filter_Click(object sender, RoutedEventArgs e)
    {
        _filter = (sender as FrameworkElement)?.Tag as string ?? "all";
        RefreshVisible();
    }

    private readonly Dictionary<string, long> _portSizes = new();

    private void LoadPortSizes()
    {
        foreach (var row in _rows.ToList())
        {
            var id = row.Effort.Id;
            if (!PortStore.PortExists(_settings, id))
            {
                row.SetSize(-1);
                continue;
            }

            if (_portSizes.TryGetValue(id, out var known))
            {
                row.SetSize(known);
                continue;
            }

            var dir = PathService.PortDir(_settings, id);
            _ = Task.Run(() =>
            {
                // The game folder is hardlinks, not extra space: count only the port's own files.
                var bytes = DirSize(Path.Combine(dir, "app"))
                            + DirSize(Path.Combine(dir, "archive"))
                            + DirSize(Path.Combine(dir, "logs"));

                Dispatcher.BeginInvoke(new Action(() =>
                {
                    _portSizes[id] = bytes;
                    row.SetSize(bytes);
                }));
            });
        }
    }

    private static long DirSize(string dir)
    {
        long total = 0;
        try
        {
            foreach (var file in Directory.EnumerateFiles(dir, "*", SearchOption.AllDirectories))
            {
                try { total += new FileInfo(file).Length; } catch { }
            }
        }
        catch { }

        return total;
    }

    /// <summary>Singular/plural user-facing counts, never "1 file(s)".</summary>
    private static string Count(int n, string singular, string? plural = null) =>
        n + " " + (n == 1 ? singular : plural ?? singular + "s");

    private void UpdateSortHeads()
    {
        var arrow = _sortDesc ? " ▾" : " ▴";
        FitHead.Content = "FIT" + (_sortKey == "fit" ? arrow : "");
        SpeedHead.Content = "SPEED" + (_sortKey == "speed" ? arrow : "");
        GraphicsHead.Content = "GRAPHICS" + (_sortKey == "graphics" ? arrow : "");
        ProgressHead.Content = "PROGRESS" + (_sortKey == "progress" ? arrow : "");
        ReviewsHead.Content = "REVIEWS" + (_sortKey == "reviews" ? arrow : "");
    }

    private List<Effort> DetectNewPorts(List<Effort> ordered)
    {
        var ids = ordered.Select(e => e.Id).ToList();
        var known = _settings.KnownPorts;

        // First run: everything is new, but nothing is "news".
        if (known.Count == 0)
        {
            _settings.KnownPorts = ids;
            return new List<Effort>();
        }

        var fresh = ordered.Where(e => !known.Contains(e.Id)).ToList();
        foreach (var id in ids)
            if (!known.Contains(id)) known.Add(id);

        return fresh;
    }

    private void NotifyNewPorts(List<Effort> fresh)
    {
        if (!_settings.NotifyNewPorts) return;

        var interesting = fresh.Where(e => e.Fit >= 70).OrderByDescending(e => e.Fit).Take(3).ToList();
        if (interesting.Count == 0) return;

        var title = interesting.Count == 1 ? "New GTA VI port" : $"{interesting.Count} new GTA VI ports";
        var body = string.Join("\n", interesting.Select(e => $"{e.Name} — fit {e.Fit}/100, {e.Fps:0} fps ({(e.Gpu.Length > 0 ? string.Join("/", e.Gpu) : "any GPU")})"));
        try
        {
            _notifier ??= new Notifier();
            _notifier.Notify(title, body);
        }
        catch
        {
            // no tray, no Explorer, no notification: never let that break a check
        }
    }

    private void ShowCheck(bool checking, string? label)
    {
        if (checking)
        {
            CheckBar.Visibility = Visibility.Visible;
            CheckBar.IsIndeterminate = true;
            CheckText.Text = label ?? "Checking…";
            CheckText.Foreground = Brush("TextBrush");
            if (_portsActivity is not null)
                ActivityCenter.Shared.Update(_portsActivity, null, label ?? "Checking…");
        }
        else
        {
            CheckBar.Visibility = Visibility.Collapsed;
            CheckBar.IsIndeterminate = false;
            UpdateCheckText();
        }
    }

    private void UpdateCheckText()
    {
        if (CheckBar.Visibility == Visibility.Visible) return;
        if (string.IsNullOrWhiteSpace(_settings.LastCheckUtc) ||
            !DateTime.TryParse(_settings.LastCheckUtc, null, System.Globalization.DateTimeStyles.RoundtripKind, out var last))
        {
            CheckText.Text = "not checked yet";
            CheckText.Foreground = Brush("MutedBrush");
            return;
        }
        CheckText.Text = "checked " + Ago(last);
        CheckText.Foreground = Brush("MutedBrush");
    }

    private async void Refresh_Click(object sender, RoutedEventArgs e)
    {
        RefreshButton.IsEnabled = false;
        await LoadPortsAsync(true, notify: true);
        RefreshButton.IsEnabled = true;
    }


    // ---------------------------------------------------------------- tabs

    private IEnumerable<RadioButton> TabButtons()
    {
        yield return TabPlay;
        yield return TabPorts;
        yield return TabMods;
        yield return TabSessions;
        yield return TabSettings;
    }

    private void Tab_Checked(object sender, RoutedEventArgs e)
    {
        if (!_uiReady) return;
        ShowTab((sender as RadioButton)?.Tag as string ?? "play");
        var selected = sender as RadioButton;
        foreach (var tab in TabButtons())
        {
            var active = ReferenceEquals(tab, selected);
            var target = active ? 44 : tab.IsMouseOver ? 32 : 26;
            AnimateTabBar(tab, target, overshoot: active);
        }
        if (selected is not null)
        {
            _selectAnimatingTab = selected;
            Dispatcher.BeginInvoke(DispatcherPriority.Input, new Action(() =>
            {
                if (ReferenceEquals(_selectAnimatingTab, selected)) _selectAnimatingTab = null;
            }));
        }
    }

    private void Tab_Click(object sender, RoutedEventArgs e)
    {
        if (sender is not RadioButton tab || ReferenceEquals(_selectAnimatingTab, tab)) return;
        if (tab.IsChecked == true)
        {
            AnimateTabBar(tab, 44, overshoot: true);
            AnimateTabBg(tab, tab.IsMouseOver);
        }
    }

    private void Tab_MouseEnter(object sender, MouseEventArgs e)
    {
        if (sender is RadioButton tab) TabHover(tab, true);
    }

    private void Tab_MouseLeave(object sender, MouseEventArgs e)
    {
        if (sender is RadioButton tab) TabHover(tab, false);
    }

    private void TabHover(RadioButton tab, bool hovered)
    {
        AnimateTabBg(tab, hovered);
        AnimateTabBar(tab, tab.IsChecked == true ? 44 : hovered ? 32 : 26, overshoot: false);
    }

    private void AnimateTabBg(RadioButton tab, bool hovered)
    {
        if (tab.Template?.FindName("hoverBg", tab) is not Border bg) return;
        var target = hovered ? (tab.IsChecked == true ? 0.35 : 0.55) : 0.0;
        if (_settings.ReduceMotion)
        {
            bg.BeginAnimation(OpacityProperty, null);
            bg.Opacity = target;
            return;
        }
        var anim = new DoubleAnimation(bg.Opacity, target, TimeSpan.FromMilliseconds(140))
        {
            EasingFunction = new CubicEase { EasingMode = EasingMode.EaseOut },
            FillBehavior = FillBehavior.HoldEnd
        };
        bg.BeginAnimation(OpacityProperty, anim);
    }

    private static Rect TabBarClipRect(double width) => new((52 - width) / 2, 0, width, 4);

    private static RectangleGeometry EditableClip(Border line)
    {
        if (line.Clip is RectangleGeometry clip && !clip.IsFrozen) return clip;
        var editable = line.Clip is RectangleGeometry existing
            ? (RectangleGeometry)existing.Clone()
            : new RectangleGeometry(new Rect(13, 0, 26, 4), 2, 2);
        line.Clip = editable;
        return editable;
    }

    private void ApplyInitialTabBars()
    {
        foreach (var tab in TabButtons())
        {
            if (tab.Template?.FindName("line", tab) is not Border line) continue;
            EditableClip(line).Rect = TabBarClipRect(tab.IsChecked == true ? 44 : 26);
        }
    }

    private void AnimateTabBar(RadioButton tab, double target, bool overshoot)
    {
        if (tab.Template?.FindName("line", tab) is not Border line) return;
        var clip = EditableClip(line);
        var from = _tabBarWidths.TryGetValue(tab, out var current)
            ? current
            : tab.IsChecked == true ? 44 : 26;
        if (overshoot) from = Math.Min(from, 26);
        _tabBarWidths[tab] = target;
        if (_settings.ReduceMotion)
        {
            clip.BeginAnimation(RectangleGeometry.RectProperty, null);
            clip.Rect = TabBarClipRect(target);
            return;
        }
        if (Math.Abs(from - target) < 0.01 && !overshoot) return;
        var anim = new RectAnimation(TabBarClipRect(from), TabBarClipRect(target),
            TimeSpan.FromMilliseconds(overshoot ? 320 : 170))
        {
            EasingFunction = overshoot
                ? new BackEase { Amplitude = 0.45, EasingMode = EasingMode.EaseOut }
                : new CubicEase { EasingMode = EasingMode.EaseOut },
            FillBehavior = FillBehavior.HoldEnd
        };
        clip.BeginAnimation(RectangleGeometry.RectProperty, anim);
    }

    private void SelectTab(string key)
    {
        switch (key)
        {
            case "ports": TabPorts.IsChecked = true; break;
            case "mods": TabMods.IsChecked = true; break;
            case "sessions": TabSessions.IsChecked = true; break;
            case "settings": TabSettings.IsChecked = true; break;
            default: TabPlay.IsChecked = true; break;
        }
    }

    private void ShowTab(string key)
    {
        PlayPage.Visibility = key == "play" ? Visibility.Visible : Visibility.Collapsed;
        PortsPage.Visibility = key == "ports" ? Visibility.Visible : Visibility.Collapsed;
        ModsPage.Visibility = key == "mods" ? Visibility.Visible : Visibility.Collapsed;
        SessionsPage.Visibility = key == "sessions" ? Visibility.Visible : Visibility.Collapsed;
        SettingsPage.Visibility = key == "settings" ? Visibility.Visible : Visibility.Collapsed;

        if (_uiReady)
        {
            _settings.LastTab = key;
            PortStore.SaveSettings(_settings);
        }

        if (key == "play") RefreshPlay();
        else if (key == "mods") RefreshModsIfNeeded();
        else if (key == "sessions") RefreshSessions();
        else if (key == "settings") ShowSettingsPage();
        if (GamePad.InUse && IsLoaded) FocusPage(key);
    }

    // ---------------------------------------------------------------- controller

    private void OnPadStateChanged(bool _) =>
        Dispatcher.BeginInvoke(new Action(RefreshPadBar));

    /// <summary>
    /// The hint bar is for the pad: a mouse click or a real key hides it, and the next pad press
    /// brings it back. The focus ring follows the same rule.
    /// </summary>
    private void RefreshPadBar()
    {
        if (PadBar is null) return;
        var show = GamePad.Connected && GamePad.InUse;
        PadBar.Visibility = show ? Visibility.Visible : Visibility.Collapsed;
        if (!show)
        {
            FocusRing.Clear(this);
            return;
        }
        // A pad press in a dialog belongs to that dialog; this window must not take the focus back.
        if (!IsActive) return;
        FocusDefault();
        FocusRing.Refresh(this);
    }

    /// <summary>Puts the keyboard focus on the thing the current page should start with.</summary>
    private void FocusDefault()
    {
        if (Keyboard.FocusedElement is UIElement focused && focused.IsVisible) return;
        FocusPage(PlayPage.Visibility == Visibility.Visible ? "play"
            : PortsPage.Visibility == Visibility.Visible ? "ports"
            : ModsPage.Visibility == Visibility.Visible ? "mods"
            : SessionsPage.Visibility == Visibility.Visible ? "sessions" : "settings");
    }

    /// <summary>The first control of a page: the selected port, the Play button, or Settings' first field.</summary>
    private void FocusPage(string key)
    {
        if (key == "ports" && PortList.Items.Count > 0)
        {
            var index = Math.Max(0, PortList.SelectedIndex);
            PortList.ScrollIntoView(PortList.Items[index]);
            if (PortList.ItemContainerGenerator.ContainerFromIndex(index) is ListBoxItem item)
            {
                item.Focus();
                return;
            }
            PortList.Focus();
            return;
        }
        if (key == "play" && PlayNowButton.IsEnabled)
        {
            PlayNowButton.Focus();
            return;
        }
        if (key == "mods")
        {
            var first = ModCards.Children.OfType<FrameworkElement>().FirstOrDefault(c => c.Focusable);
            if (first is not null)
            {
                first.Focus();
                return;
            }
        }
        if (key == "sessions")
        {
            var first = FocusableControls(SessionsPage).FirstOrDefault();
            if (first is not null)
            {
                first.Focus();
                return;
            }
        }
        if (key == "settings") FocusFirstVisible(SettingsHost);
    }

    protected override void OnPreviewKeyDown(KeyEventArgs e)
    {
        base.OnPreviewKeyDown(e);
        if (e.Handled) return;
        var key = e.Key == Key.System ? e.SystemKey : e.Key;

        // Shoulders change page, but only as the pad's keys: Page Up/Down stay the keyboard's
        // scroll keys, and the wheel stays the mouse's.
        if (GamePad.Injecting && (key is Key.PageUp or Key.PageDown))
        {
            CycleTab(key == Key.PageDown ? 1 : -1);
            e.Handled = true;
            return;
        }
        if (GamePad.Injecting && key == Key.Apps)
        {
            SelectTab(SettingsPage.Visibility == Visibility.Visible ? "play" : "settings");
            e.Handled = true;
            return;
        }

        if (key == Key.Escape)
        {
            if (Keyboard.FocusedElement is ComboBox open && open.IsDropDownOpen)
            {
                open.IsDropDownOpen = false;
                e.Handled = true;
                return;
            }
            // B in the open port card goes back to the list, so another port can be chosen.
            if (PortsPage.Visibility == Visibility.Visible
                && Keyboard.FocusedElement is UIElement inCard && IsInCard(inCard)
                && PortList.SelectedIndex >= 0)
            {
                FocusListRow();
                if (PortList.SelectedItem is { } selected) PortList.ScrollIntoView(selected);
                e.Handled = true;
                return;
            }
            if (SessionsPage.Visibility == Visibility.Visible
                && SessionDetailScroll.Visibility == Visibility.Visible)
            {
                RefreshSessions();
                e.Handled = true;
                return;
            }
            // B in a mod's page goes back to the catalogue.
            if (ModsPage.Visibility == Visibility.Visible
                && ModDetailScroll.Visibility == Visibility.Visible)
            {
                ModDetailScroll.Visibility = Visibility.Collapsed;
                ModsHome.Visibility = Visibility.Visible;
                e.Handled = true;
                return;
            }
            if (PlayPage.Visibility != Visibility.Visible) { SelectTab("play"); e.Handled = true; }
            return;
        }

        var onPorts = PortsPage.Visibility == Visibility.Visible;
        var focus = Keyboard.FocusedElement as UIElement;

        if (Keyboard.FocusedElement is ComboBox openPicker && openPicker.IsDropDownOpen) return;
        if (GamePad.Injecting && (key is Key.Enter or Key.Return)
            && Keyboard.FocusedElement is ComboBox picker && picker.IsEnabled)
        {
            picker.IsDropDownOpen = true;
            e.Handled = true;
            return;
        }

        if (key is Key.Up or Key.Down or Key.Left or Key.Right)
        {
            // On the tab strip, left and right change page and down steps into the page.
            if (focus is RadioButton tab && (tab == TabPlay || tab == TabPorts || tab == TabMods
                                             || tab == TabSessions || tab == TabSettings))
            {
                if (key is Key.Right) CycleTab(1);
                else if (key is Key.Left) CycleTab(-1);
                else if (key is Key.Down) FocusPage(PlayPage.Visibility == Visibility.Visible ? "play"
                    : PortsPage.Visibility == Visibility.Visible ? "ports"
                    : ModsPage.Visibility == Visibility.Visible ? "mods"
                    : SessionsPage.Visibility == Visibility.Visible ? "sessions" : "settings");
                else return;
                e.Handled = true;
                return;
            }

            // Up and down browse the port list when it, its filter box, or nothing has the focus.
            if (onPorts && key is Key.Up or Key.Down
                && (focus is null || focus is TextBoxBase || IsInPortList(focus)))
            {
                MovePort(key == Key.Down ? 1 : -1);
                e.Handled = true;
                return;
            }

            // Controls that use the arrows themselves keep them.
            if (focus is TextBoxBase or Slider or ComboBox) return;

            // Right steps out of the list and into the card; left steps back out of it.
            if (onPorts && key == Key.Right && IsInPortList(focus))
            {
                FocusDetail();
                e.Handled = true;
                return;
            }
            if (onPorts && key == Key.Left && IsInCard(focus))
            {
                FocusListRow();
                e.Handled = true;
                return;
            }

            if (MoveFocusByPosition(focus, key))
            {
                e.Handled = true;
                return;
            }

            // Nothing in that direction has the focus: the stick scrolls the page under the ring.
            if (key is Key.Up or Key.Down) ScrollPage(key == Key.Down ? 72 : -72);
            e.Handled = true;
            return;
        }

        if (key is not (Key.Enter or Key.Return)) return;
        if (focus is TextBoxBase) return;

        if (focus is ButtonBase button && button.IsEnabled)
        {
            PadInput.Press(button);
            e.Handled = true;
        }
        else if (focus is ComboBox combo && combo.IsEnabled)
        {
            combo.IsDropDownOpen = true;
            e.Handled = true;
        }
        else if (onPorts && PortList.SelectedIndex >= 0 && !_busy)
        {
            // A on a port opens its card at the first action; B goes back to the list.
            OpenSelectedPort();
            e.Handled = true;
        }
        else if (PlayPage.Visibility == Visibility.Visible && PlayNowButton.IsEnabled && !_busy)
        {
            PlayNow_Click(PlayNowButton, new RoutedEventArgs());
            e.Handled = true;
        }
    }

    /// <summary>True when the focus is a row of the port list (by where it sits, not by its type).</summary>
    private bool IsInPortList(UIElement? focus)
    {
        if (focus is null) return false;
        var box = Bounds(focus);
        var list = Bounds(PortList);
        if (box.IsEmpty || list.IsEmpty) return false;
        var centre = new Point(box.Left + box.Width / 2, box.Top + box.Height / 2);
        return list.Contains(centre);
    }

    /// <summary>True when the control sits to the right of the port list, in the open card.</summary>
    private bool IsInCard(UIElement? focus)
    {
        if (focus is null) return false;
        var box = Bounds(focus);
        var list = Bounds(PortList);
        return !box.IsEmpty && !list.IsEmpty && box.Left >= list.Right - 1;
    }

    /// <summary>The first button of the open card, for stepping out of the list with right or left.</summary>
    private void FocusDetail()
    {
        var first = FocusableControls(DetailPanel)
            .OrderBy(e => Bounds(e).Top)
            .ThenBy(e => Bounds(e).Left)
            .FirstOrDefault();
        if (first is not null) first.Focus();
    }

    /// <summary>A on a port row: show its card at the main action, ready to press.</summary>
    private void OpenSelectedPort()
    {
        if (PortList.SelectedIndex < 0) return;
        DetailScroll?.ScrollToTop();
        if (_primary is { IsVisible: true, IsEnabled: true }) _primary.Focus();
        else FocusDetail();
    }

    /// <summary>The selected port row, for stepping back out of the card.</summary>
    private void FocusListRow()
    {
        var index = Math.Max(0, PortList.SelectedIndex);
        if (PortList.ItemContainerGenerator.ContainerFromIndex(index) is ListBoxItem item) item.Focus();
        else PortList.Focus();
    }

    private void CycleTab(int step)
    {
        var keys = new[] { "play", "ports", "mods", "sessions", "settings" };
        var current = PlayPage.Visibility == Visibility.Visible ? "play"
            : PortsPage.Visibility == Visibility.Visible ? "ports"
            : ModsPage.Visibility == Visibility.Visible ? "mods"
            : SessionsPage.Visibility == Visibility.Visible ? "sessions" : "settings";
        var index = Array.IndexOf(keys, current);
        SelectTab(keys[(index + step + keys.Length) % keys.Length]);
    }

    /// <summary>Moves the focus to the nearest control in the arrow's direction, by position.</summary>
    private bool MoveFocusByPosition(UIElement? current, Key key)
    {
        if (current is null || !current.IsVisible) return FocusFirstVisible(CurrentPage());

        var from = Bounds(current);
        if (from.IsEmpty) return FocusFirstVisible(CurrentPage());
        var cx = from.Left + from.Width / 2;
        var cy = from.Top + from.Height / 2;

        UIElement? best = null;
        var bestCost = double.MaxValue;
        var region = IsInCard(current) ? (DependencyObject)DetailPanel : CurrentPage();
        var inList = IsInPortList(current);
        foreach (var candidate in FocusableControls(region))
        {
            if (ReferenceEquals(candidate, current)) continue;
            // A card control moves along the card; only the left key steps back to the list.
            if (!inList && candidate is ListBoxItem) continue;
            var box = Bounds(candidate);
            if (box.IsEmpty || box.Width < 6 || box.Height < 6) continue;

            var dx = box.Left + box.Width / 2 - cx;
            var dy = box.Top + box.Height / 2 - cy;
            double ahead;
            double across;
            switch (key)
            {
                case Key.Up: ahead = -dy; across = Math.Abs(dx); break;
                case Key.Down: ahead = dy; across = Math.Abs(dx); break;
                case Key.Left: ahead = -dx; across = Math.Abs(dy); break;
                default: ahead = dx; across = Math.Abs(dy); break;
            }
            if (ahead <= 4) continue;
            var cost = ahead + across * 1.8;
            if (cost >= bestCost) continue;
            bestCost = cost;
            best = candidate;
        }
        return best is not null && best.Focus();
    }

    private DependencyObject CurrentPage() =>
        PlayPage.Visibility == Visibility.Visible ? PlayPage
        : PortsPage.Visibility == Visibility.Visible ? PortsPage
        : ModsPage.Visibility == Visibility.Visible ? ModsPage
        : SessionsPage.Visibility == Visibility.Visible ? SessionsPage : SettingsPage;

    private Rect Bounds(UIElement element)
    {
        try
        {
            return element.TransformToAncestor(this).TransformBounds(new Rect(element.RenderSize));
        }
        catch
        {
            return Rect.Empty;
        }
    }

    /// <summary>Every control the arrows may land on, in this window.</summary>
    private static IEnumerable<UIElement> FocusableControls(DependencyObject root)
    {
        var count = VisualTreeHelper.GetChildrenCount(root);
        for (var i = 0; i < count; i++)
        {
            var child = VisualTreeHelper.GetChild(root, i);
            if (child is UIElement element && element.Focusable && element.IsVisible && element.IsEnabled
                && element is not ScrollBar)
                yield return element;
            foreach (var nested in FocusableControls(child)) yield return nested;
        }
    }

    /// <summary>The topmost control of a page, for when nothing sensible has the focus.</summary>
    private bool FocusFirstVisible(DependencyObject page)
    {
        var first = FocusableControls(page)
            .OrderBy(e => Bounds(e).Top)
            .ThenBy(e => Bounds(e).Left)
            .FirstOrDefault();
        return first is not null && first.Focus();
    }

    /// <summary>The visible page scrolls a little per step, so a hold reads as one motion.</summary>
    private bool ScrollPage(double delta)
    {
        ScrollViewer? viewer = PlayPage.Visibility == Visibility.Visible ? PlayScroll
            : SettingsPage.Visibility == Visibility.Visible ? FirstScroller(SettingsHost)
            : DetailScroll;
        if (viewer is null || viewer.ScrollableHeight <= 0) return false;
        viewer.ScrollToVerticalOffset(Math.Clamp(viewer.VerticalOffset + delta, 0, viewer.ScrollableHeight));
        return true;
    }

    private static ScrollViewer? FirstScroller(DependencyObject root)
    {
        if (root is ScrollViewer viewer) return viewer;
        var count = VisualTreeHelper.GetChildrenCount(root);
        for (var i = 0; i < count; i++)
        {
            var found = FirstScroller(VisualTreeHelper.GetChild(root, i));
            if (found is not null) return found;
        }
        return null;
    }

    /// <summary>Moves the port list by one row and keeps the card and the scroll in step.</summary>
    private void MovePort(int step)
    {
        if (PortList.Items.Count == 0) return;
        var next = PortList.SelectedIndex < 0 ? 0
            : Math.Clamp(PortList.SelectedIndex + step, 0, PortList.Items.Count - 1);
        PortList.SelectedIndex = next;
        PortList.ScrollIntoView(PortList.Items[next]);
        // Leave a search box alone, so a filter can still be typed after browsing.
        if (Keyboard.FocusedElement is not TextBoxBase
            && PortList.ItemContainerGenerator.ContainerFromIndex(next) is ListBoxItem item)
            item.Focus();
    }

    // ---------------------------------------------------------------- sessions

    private sealed record SessionPortChoice(string? Id, string Label)
    {
        public override string ToString() => Label;
    }

    private string SessionKey(SessionReport report) => report.PortId + "/" + report.Id;

    private void SessionFilter_Changed(object sender, SelectionChangedEventArgs e)
    {
        if (!_uiReady || _sessionFilterBusy) return;
        _sessionPort = (SessionPortFilter.SelectedItem as SessionPortChoice)?.Id;
        _sessionRange = int.TryParse((SessionRangeFilter.SelectedItem as ComboBoxItem)?.Tag as string, out var days)
            ? days : 0;
        _sessionSort = (SessionSortFilter.SelectedItem as ComboBoxItem)?.Tag as string ?? "new";
        RefreshSessions(keepSelection: false);
    }

    /// <summary>The sessions the filters select, in the chosen order.</summary>
    private List<SessionReport> SelectedSessions()
    {
        var cutoff = _sessionRange > 0 ? DateTimeOffset.Now.AddDays(-_sessionRange) : (DateTimeOffset?)null;
        var rows = _sessions
            .Where(s => (_sessionPort is null || s.PortId == _sessionPort)
                        && (cutoff is null || s.Started >= cutoff.Value))
            .ToList();
        rows.Sort((a, b) => _sessionSort switch
        {
            "avg" => b.AvgFps.CompareTo(a.AvgFps),
            "low" => b.Low1Fps.CompareTo(a.Low1Fps),
            "long" => b.Seconds.CompareTo(a.Seconds),
            _ => b.Started.CompareTo(a.Started)
        });
        return rows;
    }

    /// <summary>The length-weighted average of one figure over the runs that measured it.</summary>
    private static double Weighted(IEnumerable<SessionReport> rows, Func<SessionReport, double> value)
    {
        double total = 0, weight = 0;
        foreach (var row in rows)
        {
            var v = value(row);
            if (!(v > 0)) continue;
            var w = row.MeasuredSeconds > 0 ? row.MeasuredSeconds : row.Seconds;
            if (!(w > 0)) continue;
            total += v * w;
            weight += w;
        }
        return weight > 0 ? total / weight : 0;
    }

    /// <summary>The cards: one per session, a brief report with its own frame-rate graph.</summary>
    private void RefreshSessions(bool keepSelection = true)
    {
        if (SessionCards is null) return;
        _sessions = SessionStore.List(_settings);

        var ports = _sessions.Select(s => (s.PortId, s.PortName))
            .DistinctBy(p => p.PortId)
            .OrderBy(p => p.PortName, StringComparer.OrdinalIgnoreCase)
            .ToList();
        var wanted = ports.Count + 1;
        if (!_sessionFilterReady || SessionPortFilter.Items.Count != wanted)
        {
            _sessionFilterReady = true;
            _sessionFilterBusy = true;
            try
            {
                var keep = _sessionPort;
                SessionPortFilter.Items.Clear();
                SessionPortFilter.Items.Add(new SessionPortChoice(null, "All ports"));
                foreach (var (id, name) in ports) SessionPortFilter.Items.Add(new SessionPortChoice(id, name));
                SessionPortFilter.SelectedIndex = Math.Max(0, ports.FindIndex(p => p.PortId == keep) + 1);
                _sessionPort = (SessionPortFilter.SelectedItem as SessionPortChoice)?.Id;
            }
            finally
            {
                _sessionFilterBusy = false;
            }
        }
        else if (SessionPortFilter.SelectedIndex < 0) SessionPortFilter.SelectedIndex = 0;

        SessionCards.Children.Clear();
        _metricGrid = null;
        _sessionGridFixed = false;
        SessionsHome.Visibility = Visibility.Visible;
        SessionDetailScroll.Visibility = Visibility.Collapsed;

        var shown = SelectedSessions();
        RenderSessionSummary(shown);
        RenderSessionPorts(shown);

        if (_sessions.Count == 0)
        {
            _sessionGridFixed = true;
            SessionCards.Columns = 1;
            SessionsHint.Text = "Nothing kept yet. Play a port and its report lands here.";
            SessionCards.Children.Add(EmptySessionCard(
                "No sessions yet",
                "Press Play on any port. When it closes, its frame times, the time in each band, its " +
                "memory and the build's own notes are kept here."));
            return;
        }

        if (shown.Count == 0)
        {
            _sessionGridFixed = true;
            SessionCards.Columns = 1;
            SessionsHint.Text = $"{_sessions.Count} kept. Nothing matches these filters.";
            SessionCards.Children.Add(EmptySessionCard("No sessions for this view",
                "Change the port, range or sort above, or play a port with reports on."));
            return;
        }

        var frames = shown.Count(s => s.HasFrames);
        SessionsHint.Text = $"{shown.Count} {(shown.Count == 1 ? "session" : "sessions")} · "
                            + $"{SessionFormat.Duration(shown.Sum(s => s.Seconds))} played"
                            + (frames < shown.Count ? $" · {frames} with frame times" : "")
                            + (_sessionPort is null && _sessionRange == 0 ? " · the last 20 per port" : "")
                            + ". Open a card for the full report.";
        foreach (var report in shown) SessionCards.Children.Add(SessionCard(report));
        UpdateSessionColumns();
    }

    /// <summary>Which port runs best on this PC, from the runs in range; a row filters to it.</summary>
    private void RenderSessionPorts(IReadOnlyList<SessionReport> rows)
    {
        if (SessionPortRows is null || SessionPortOverview is null) return;
        SessionPortRows.Children.Clear();
        var groups = rows.GroupBy(r => (r.PortId, r.PortName))
            .Select(g => new
            {
                Id = g.Key.PortId,
                Name = g.Key.PortName,
                Runs = g.ToList()
            })
            .ToList();
        if (groups.Count < 2)
        {
            SessionPortOverview.Visibility = Visibility.Collapsed;
            return;
        }
        SessionPortOverview.Visibility = Visibility.Visible;

        Grid Row(IEnumerable<string> cells, bool header)
        {
            var grid = new Grid { Margin = new Thickness(10, 6, 10, 6) };
            var widths = new[] { 0.0, 58, 74, 74, 104, 92 };
            for (var i = 0; i < widths.Length; i++)
                grid.ColumnDefinitions.Add(new ColumnDefinition
                {
                    Width = i == 0
                        ? new GridLength(2, GridUnitType.Star)
                        : new GridLength(widths[i])
                });
            var index = 0;
            foreach (var text in cells)
            {
                var label = new TextBlock
                {
                    Text = text,
                    Style = (Style)FindResource(header ? "ColHead" : "Mono"),
                    FontSize = header ? 9.5 : 11.5,
                    TextAlignment = index == 0 ? TextAlignment.Left : TextAlignment.Right,
                    VerticalAlignment = VerticalAlignment.Center
                };
                if (!header && index == 0)
                {
                    label.FontWeight = FontWeights.SemiBold;
                    label.FontSize = 12.5;
                }
                if (!header && index == 2) label.Foreground = Brush("AccentBrush");
                else if (!header) label.Foreground = Brush("TextBrush");
                Grid.SetColumn(label, index++);
                grid.Children.Add(label);
            }
            return grid;
        }

        SessionPortRows.Children.Add(Row(
            new[] { "PORT", "RUNS", "AVG FPS", "1% LOW", "PLAYED", "LAST RUN" }, true));
        foreach (var group in groups.OrderByDescending(g =>
                     Weighted(g.Runs.Where(r => r.HasFrames), r => r.AvgFps)))
        {
            var framed = group.Runs.Where(r => r.HasFrames).ToList();
            var avg = Weighted(framed, r => r.AvgFps);
            var low = Weighted(framed, r => r.Low1Fps);
            var last = group.Runs.Max(r => r.Started);
            var row = new Button
            {
                Style = (Style)FindResource("TableRow"),
                ToolTip = "Show only " + group.Name,
                Content = Row(new[]
                {
                    group.Name,
                    group.Runs.Count.ToString(),
                    avg > 0 ? $"{avg:0.0}" : "—",
                    low > 0 ? $"{low:0.0}" : "—",
                    SessionFormat.Duration(group.Runs.Sum(r => r.Seconds)),
                    last.LocalDateTime.ToString("d MMM")
                }, false)
            };
            var id = group.Id;
            row.Click += (_, _) =>
            {
                _sessionPort = id;
                _sessionFilterBusy = true;
                try
                {
                    var choice = SessionPortFilter.Items.OfType<SessionPortChoice>()
                        .FirstOrDefault(c => c.Id == id);
                    if (choice is not null) SessionPortFilter.SelectedItem = choice;
                }
                finally
                {
                    _sessionFilterBusy = false;
                }
                RefreshSessions(keepSelection: false);
            };
            SessionPortRows.Children.Add(row);
        }
    }

    /// <summary>Runs, time, weighted fps and 1% low, and ports: the figures the filters select.</summary>
    private void RenderSessionSummary(IReadOnlyList<SessionReport> rows)
    {
        if (SessionSummary is null || SessionSummaryBorder is null) return;
        SessionSummary.Children.Clear();
        if (rows.Count == 0)
        {
            SessionSummaryBorder.Visibility = Visibility.Collapsed;
            return;
        }
        SessionSummaryBorder.Visibility = Visibility.Visible;

        var framed = rows.Where(r => r.HasFrames).ToList();
        var avg = Weighted(framed, r => r.AvgFps);
        var low = Weighted(framed, r => r.Low1Fps);
        var ports = rows.Select(r => r.PortId).Distinct().Count();

        void Cell(string value, string label, string color)
        {
            var cell = new StackPanel { Margin = new Thickness(0, 0, 10, 0) };
            cell.Children.Add(new TextBlock
            {
                Text = value,
                Style = (Style)FindResource("Mono"),
                FontSize = 23,
                FontWeight = FontWeights.SemiBold,
                Foreground = Brush(color)
            });
            cell.Children.Add(new TextBlock
            {
                Text = label,
                Style = (Style)FindResource("ColHead"),
                Margin = new Thickness(0, 2, 0, 0)
            });
            SessionSummary.Children.Add(cell);
        }

        Cell(rows.Count.ToString(), "RUNS", "Chart3");
        Cell(SessionFormat.Duration(rows.Sum(r => r.Seconds)), "TIME PLAYED", "Chart2");
        Cell(avg > 0 ? $"{avg:0.0} fps" : "—", "AVERAGE FPS", "AccentBrush");
        Cell(low > 0 ? $"{low:0.0} fps" : "—", "WEIGHTED 1% LOW", "WarnBrush");
        Cell(ports.ToString(), ports == 1 ? "PORT" : "PORTS", "MutedBrush");
    }

    /// <summary>Draw the Sessions tab, and the first report, to PNG for the README.</summary>
    public void PreviewSessions(string folder)
    {
        SelectTab("sessions");
        RefreshSessions(keepSelection: false);
        RenderContent(Path.Combine(folder, "sessions.png"));
        if (_sessions.Count > 0)
        {
            OpenSession(_sessions[0]);
            RenderContent(Path.Combine(folder, "session.png"));
        }
    }

    /// <summary>Draw the port detail (the VERSION picker at the top) for a preview.</summary>
    public void PreviewPort(string path, string? portId = null)
    {
        SelectTab("ports");
        var row = (portId is null ? null : _rows.FirstOrDefault(r =>
                      string.Equals(r.Effort.Id, portId, StringComparison.OrdinalIgnoreCase)
                      || r.Effort.Name.Contains(portId, StringComparison.OrdinalIgnoreCase)))
                  ?? _rows.FirstOrDefault(r => string.Equals(r.Effort.Id, "cnf", StringComparison.OrdinalIgnoreCase))
                  ?? _rows.FirstOrDefault();
        if (row is not null) PortList.SelectedItem = row;
        RenderContent(path);
    }

    /// <summary>Draw the whole window on one tab to PNG, for a layout preview.</summary>
    public void PreviewUi(string path, string? tab = null)
    {
        if (!string.IsNullOrWhiteSpace(tab)) SelectTab(tab);
        Dispatcher.Invoke(() => { }, System.Windows.Threading.DispatcherPriority.Render);
        RenderContent(path);
    }

    /// <summary>Drive the tab hover and click animations, saving frames and a cursor track (frames.csv).</summary>
    public async Task PreviewTabAnimation(string folder)
    {
        Directory.CreateDirectory(folder);
        SelectTab("play");
        await Task.Delay(350);
        if (Content is not FrameworkElement root) return;
        var clock = Stopwatch.StartNew();
        var frames = new List<string>();
        var frame = 0;
        var cursor = new Point(root.ActualWidth * 0.5, 135);
        var lastHover = "";
        var firstTab = TabPlay.TranslatePoint(new Point(0, 0), root);
        var lastTab = TabSettings.TranslatePoint(new Point(TabSettings.ActualWidth, 0), root);
        var cropX = Math.Max(0, firstTab.X - 24);
        var cropW = Math.Min(root.ActualWidth - cropX, lastTab.X - firstTab.X + 48);
        var crop = new Rect(cropX, 0, cropW, 150);
        File.WriteAllText(Path.Combine(folder, "crop.txt"),
            $"{crop.X.ToString("0.##", System.Globalization.CultureInfo.InvariantCulture)}," +
            $"{crop.Y.ToString("0.##", System.Globalization.CultureInfo.InvariantCulture)}," +
            $"{crop.Width.ToString("0.##", System.Globalization.CultureInfo.InvariantCulture)}," +
            $"{crop.Height.ToString("0.##", System.Globalization.CultureInfo.InvariantCulture)}");

        Point TabCenter(RadioButton tab) =>
            tab.TranslatePoint(new Point(tab.ActualWidth / 2, tab.ActualHeight / 2), root);

        void RenderCrop(string path)
        {
            var visual = new DrawingVisual();
            using (var dc = visual.RenderOpen())
            {
                dc.DrawRectangle((Brush)FindResource("WindowBrush"), null,
                    new Rect(0, 0, crop.Width, crop.Height));
                var brush = new VisualBrush(root)
                {
                    Viewbox = crop,
                    ViewboxUnits = BrushMappingMode.Absolute,
                    Viewport = new Rect(0, 0, crop.Width, crop.Height),
                    ViewportUnits = BrushMappingMode.Absolute,
                    Stretch = Stretch.Fill
                };
                dc.DrawRectangle(brush, null, new Rect(0, 0, crop.Width, crop.Height));
            }
            var bmp = new RenderTargetBitmap((int)Math.Round(crop.Width), (int)Math.Round(crop.Height),
                96, 96, PixelFormats.Pbgra32);
            bmp.Render(visual);
            var encoder = new PngBitmapEncoder();
            encoder.Frames.Add(BitmapFrame.Create(bmp));
            using var stream = File.Create(path);
            encoder.Save(stream);
        }

        void UpdateHover(Point p)
        {
            RadioButton? hit = null;
            foreach (var tab in TabButtons())
            {
                if (!tab.IsVisible) continue;
                var origin = tab.TranslatePoint(new Point(0, 0), root);
                if (p.X >= origin.X && p.X <= origin.X + tab.ActualWidth
                    && p.Y >= origin.Y && p.Y <= origin.Y + tab.ActualHeight)
                {
                    hit = tab;
                    break;
                }
            }
            var key = hit?.Tag as string ?? "";
            if (key == lastHover) return;
            var oldTab = TabButtons().FirstOrDefault(t => string.Equals(t.Tag as string, lastHover, StringComparison.Ordinal));
            if (oldTab is not null) TabHover(oldTab, false);
            if (hit is not null) TabHover(hit, true);
            lastHover = key;
        }

        async Task Shot(bool click)
        {
            root.UpdateLayout();
            RenderCrop(Path.Combine(folder, $"frame_{frame:000}.png"));
            frames.Add(string.Join(",",
                clock.ElapsedMilliseconds.ToString(System.Globalization.CultureInfo.InvariantCulture),
                cursor.X.ToString("0.##", System.Globalization.CultureInfo.InvariantCulture),
                cursor.Y.ToString("0.##", System.Globalization.CultureInfo.InvariantCulture),
                click ? "1" : "0"));
            frame++;
            await Task.Delay(18);
        }

        async Task MoveTo(Point to, int ms)
        {
            var from = cursor;
            var sw = Stopwatch.StartNew();
            while (true)
            {
                var t = Math.Min(1.0, sw.Elapsed.TotalMilliseconds / ms);
                var ease = 1 - Math.Pow(1 - t, 3);
                cursor = new Point(from.X + (to.X - from.X) * ease, from.Y + (to.Y - from.Y) * ease);
                UpdateHover(cursor);
                await Shot(false);
                if (t >= 1) break;
            }
        }

        async Task Hold(int ms, bool click = false)
        {
            var sw = Stopwatch.StartNew();
            while (sw.ElapsedMilliseconds < ms || sw.ElapsedMilliseconds == 0)
            {
                UpdateHover(cursor);
                await Shot(click && sw.ElapsedMilliseconds < 140);
            }
        }

        cursor = new Point(root.ActualWidth * 0.5, 135);
        await Hold(140);
        await MoveTo(TabCenter(TabPorts), 500);
        await Hold(520);
        TabPorts.IsChecked = true;
        await Hold(680, click: true);
        await MoveTo(TabCenter(TabMods), 450);
        await Hold(520);
        TabMods.IsChecked = true;
        await Hold(680, click: true);
        await MoveTo(TabCenter(TabSettings), 620);
        await Hold(420);
        TabSettings.IsChecked = true;
        await Hold(680, click: true);
        await MoveTo(TabCenter(TabPlay), 620);
        await Hold(380);
        TabPlay.IsChecked = true;
        await Hold(620, click: true);
        File.WriteAllLines(Path.Combine(folder, "frames.csv"), frames);
    }

    /// <summary>True once the tracker list has drawn at least one row, for the navigation test.</summary>
    public bool HasRows => _rows.Count > 0;

    /// <summary>Open the Mods tab already filtered to one port, so its cards are what you see.</summary>
    private void ShowModsForPort(Effort? effort)
    {
        if (effort is null) return;
        SelectTab("mods");
        if (ModSearch is not null) ModSearch.Text = "";
        if (ModPortFilter is not null)
        {
            var choice = ModPortFilter.Items.OfType<ModPortChoice>()
                .FirstOrDefault(c => string.Equals(c.Id, effort.Id, StringComparison.OrdinalIgnoreCase));
            if (choice is not null) ModPortFilter.SelectedItem = choice;
            // The catalogue may still be loading: remember the port so its choices start here.
            else _modPort = effort.Id;
        }
        ModsHome?.ScrollToTop();
    }

    /// <summary>
    /// Drives the pad's keys through the real handlers: A on a port, B back to the list, the stick
    /// moving the selection, and the shoulders changing tabs. Used by `--navtest`.
    /// </summary>
    public int NavTest()
    {
        var log = new List<string>();
        var failures = 0;
        void Check(string name, bool ok, string detail = "")
        {
            log.Add((ok ? "PASS  " : "FAIL  ") + name + (detail.Length > 0 ? "  ::  " + detail : ""));
            if (!ok) failures++;
        }

        SelectTab("ports");
        UpdateLayout();
        if (_rows.Count == 0)
        {
            log.Add("FAIL  no ports loaded");
            File.AppendAllLines(Path.Combine(PathService.LocalRoot, "navtest.log"), log);
            return 1;
        }

        PortList.SelectedIndex = 0;
        PortList.ScrollIntoView(PortList.SelectedItem);
        UpdateLayout();
        var item = PortList.ItemContainerGenerator.ContainerFromIndex(0) as ListBoxItem;
        item?.Focus();
        UpdateLayout();
        Check("a port row can take the pad focus", item is not null && item.IsKeyboardFocusWithin,
            item is null ? "no container" : item.IsKeyboardFocusWithin.ToString());

        GamePad.Simulate(Key.Enter);
        var focus = Keyboard.FocusedElement as UIElement;
        Check("A on a port opens its card", focus is not null && IsInCard(focus), focus?.GetType().Name ?? "none");
        Check("the card's main action has the ring",
            ReferenceEquals(focus, _primary) || focus is ButtonBase && IsInCard(focus),
            focus is ButtonBase button ? button.Content as string ?? button.GetType().Name : focus?.GetType().Name ?? "none");

        GamePad.Simulate(Key.Escape);
        var back = Keyboard.FocusedElement as UIElement;
        Check("B goes back to the port list", back is not null && IsInPortList(back),
            back?.GetType().Name ?? "none");

        var before = PortList.SelectedIndex;
        GamePad.Simulate(Key.Down);
        Check("the stick moves the port selection",
            PortList.SelectedIndex == Math.Min(before + 1, PortList.Items.Count - 1),
            $"{before} -> {PortList.SelectedIndex}");

        var page = CurrentPageKey();
        GamePad.Simulate(Key.PageDown);
        var next = CurrentPageKey();
        Check("RB cycles to the next tab", next != page, page + " -> " + next);
        GamePad.Simulate(Key.PageUp);
        Check("LB cycles back", CurrentPageKey() == page, page + " -> " + CurrentPageKey());

        SelectTab("mods");
        UpdateLayout();
        Check("the Mods tab opens", ModsPage.Visibility == Visibility.Visible);
        ModsHome.Visibility = Visibility.Collapsed;
        ModDetailScroll.Visibility = Visibility.Visible;
        GamePad.Simulate(Key.Escape);
        Check("B leaves a mod page", ModsHome.Visibility == Visibility.Visible
            && ModDetailScroll.Visibility == Visibility.Collapsed);
        SelectTab("ports");

        RefreshPlay();
        Check("the front screen is cached for the next start", PlayCache.Load() is not null, "cache/play.json");

        // A question in the launcher's own look must answer to the pad too: A takes the primary
        // answer, B the cancel one.
        var yes = new QuestionWindow("Navigation test", "Press A", "",
            new[] { new DialogChoice("Cancel", "cancel", Cancel: true), new DialogChoice("Continue", "ok", Primary: true) });
        yes.Show();
        yes.Activate();
        Dispatcher.Invoke(() => { }, DispatcherPriority.Loaded);
        GamePad.Simulate(Key.Enter);
        Check("A presses the primary answer in a launcher question", yes.Result == "ok", yes.Result ?? "none");
        yes.Close();

        var no = new QuestionWindow("Navigation test", "Press B", "",
            new[] { new DialogChoice("Cancel", "cancel", Cancel: true), new DialogChoice("Continue", "ok", Primary: true) });
        no.Show();
        no.Activate();
        Dispatcher.Invoke(() => { }, DispatcherPriority.Loaded);
        GamePad.Simulate(Key.Escape);
        Check("B presses Cancel in a launcher question", no.Result == "cancel", no.Result ?? "none");
        no.Close();

        // Every other window in the launcher is a plain Window with its own buttons: the shared
        // dialog handler must reach those too, not only QuestionWindow.
        var clicked = "";
        var plainCancel = new Button { Content = "Cancel", IsCancel = true, Margin = new Thickness(0, 0, 8, 0) };
        var plainOk = new Button { Content = "Continue", IsDefault = true };
        plainCancel.Click += (_, _) => clicked = "cancel";
        plainOk.Click += (_, _) => clicked = "ok";
        var row = new StackPanel { Orientation = Orientation.Horizontal, HorizontalAlignment = HorizontalAlignment.Right };
        row.Children.Add(plainCancel);
        row.Children.Add(plainOk);
        var plain = new Window { Title = "Navigation test", Width = 320, Height = 120, Content = row };
        plain.Show();
        plain.Activate();
        plainOk.Focus();
        Dispatcher.Invoke(() => { }, DispatcherPriority.Loaded);
        GamePad.Simulate(Key.Enter);
        Check("A presses a button in an ordinary launcher window", clicked == "ok", clicked.Length > 0 ? clicked : "none");
        clicked = "";
        var wasOpen = plain.IsVisible;
        GamePad.Simulate(Key.Escape);
        Check("B presses its cancel button or closes the question",
            clicked == "cancel" || (wasOpen && !plain.IsVisible),
            clicked.Length > 0 ? clicked : plain.IsVisible ? "still open" : "closed");
        plain.Close();

        File.AppendAllLines(Path.Combine(PathService.LocalRoot, "navtest.log"), log);
        return failures;
    }

    private string CurrentPageKey() =>
        PlayPage.Visibility == Visibility.Visible ? "play"
        : PortsPage.Visibility == Visibility.Visible ? "ports"
        : ModsPage.Visibility == Visibility.Visible ? "mods"
        : SessionsPage.Visibility == Visibility.Visible ? "sessions" : "settings";

    private void RenderContent(string path)
    {
        if (Content is not FrameworkElement root) return;
        root.UpdateLayout();
        var width = root.ActualWidth;
        var height = root.ActualHeight;
        if (width < 10 || height < 10) return;
        var bitmap = new RenderTargetBitmap((int)width, (int)height, 96, 96, PixelFormats.Pbgra32);
        var background = new DrawingVisual();
        using (var dc = background.RenderOpen())
            dc.DrawRectangle((Brush)FindResource("WindowBrush"), null, new Rect(0, 0, width, height));
        bitmap.Render(background);
        bitmap.Render(root);
        var encoder = new PngBitmapEncoder();
        encoder.Frames.Add(BitmapFrame.Create(bitmap));
        using var stream = File.Create(path);
        encoder.Save(stream);
    }

    /// <summary>Three across where there is room, one on a narrow window, and the same for a report's graphs.</summary>
    private void UpdateSessionColumns()
    {
        if (SessionCards is null) return;
        var width = SessionsPage.ActualWidth;
        if (!_sessionGridFixed)
        {
            var columns = width >= 1160 ? 3 : width >= 760 ? 2 : 1;
            if (SessionCards.Columns != columns) SessionCards.Columns = columns;
        }
        if (_metricGrid is not null)
        {
            var columns = width >= 900 ? 3 : width >= 560 ? 2 : 1;
            if (_metricGrid.Columns != columns) _metricGrid.Columns = columns;
        }
    }

    private UIElement EmptySessionCard(string title, string text, string action = "Open Ports",
                                       Action? onClick = null)
    {
        var stack = new StackPanel { MaxWidth = 640 };
        stack.Children.Add(Heading(title));
        stack.Children.Add(Muted(text));
        var button = new Button
        {
            Content = action,
            Style = (Style)FindResource("Secondary"),
            HorizontalAlignment = HorizontalAlignment.Left,
            Margin = new Thickness(0, 12, 0, 0)
        };
        button.Click += (_, _) => (onClick ?? (() => SelectTab("ports")))();
        stack.Children.Add(button);
        return new Border
        {
            Style = (Style)FindResource("StaticCard"),
            Padding = new Thickness(18, 16, 18, 18),
            Margin = new Thickness(0, 0, 12, 12),
            Child = stack
        };
    }

    private void OpenSession(SessionReport report)
    {
        _sessionSelected = SessionKey(report);
        LoadSession(report);
        SessionsHome.Visibility = Visibility.Collapsed;
        SessionDetailScroll.Visibility = Visibility.Visible;
        SessionDetailScroll.ScrollToTop();
        if (GamePad.InUse)
            Dispatcher.BeginInvoke(new Action(() => FocusFirstVisible(SessionDetail)));
    }

    /// <summary>One session as a card: the graph and the numbers that read it, not a plain row.</summary>
    private UIElement SessionCard(SessionReport report)
    {
        var stack = new StackPanel();
        // A thin gradient edge gives every run the same lively cue as the summary.
        stack.Children.Add(new Border
        {
            Height = 3,
            CornerRadius = new CornerRadius(2),
            Background = (Brush)FindResource("SessionAccentBrush"),
            HorizontalAlignment = HorizontalAlignment.Stretch,
            Margin = new Thickness(0, 0, 0, 9)
        });

        var top = new DockPanel { LastChildFill = true };
        if (report.Shots.Count > 0)
        {
            var chip = new Border
            {
                Style = (Style)FindResource("Chip"),
                Padding = new Thickness(6, 1, 6, 1),
                Margin = new Thickness(8, 0, 0, 0),
                VerticalAlignment = VerticalAlignment.Center,
                Child = new TextBlock
                {
                    Text = report.Shots.Count == 1 ? "1 shot" : $"{report.Shots.Count} shots",
                    Style = (Style)FindResource("ColHead"),
                    FontSize = 11
                }
            };
            DockPanel.SetDock(chip, Dock.Right);
            top.Children.Add(chip);
        }
        top.Children.Add(new TextBlock
        {
            Text = report.PortName,
            FontSize = 13,
            FontWeight = FontWeights.SemiBold,
            TextWrapping = TextWrapping.NoWrap,
            TextTrimming = TextTrimming.CharacterEllipsis,
            VerticalAlignment = VerticalAlignment.Center
        });
        stack.Children.Add(top);
        stack.Children.Add(Meta($"{report.StartedText} · played {report.DurationText}"));
        stack.Children.Add(Meta("build " + report.Build));

        stack.Children.Add(FpsChartBlock(report, compact: true));

        var stats = new UniformGrid { Columns = 3, Margin = new Thickness(0, 10, 0, 0) };
        stats.Children.Add(MiniStat(report.HasFrames ? $"{report.AvgFps:0.0} fps" : "—", "AVERAGE"));
        stats.Children.Add(MiniStat(report.HasFrames ? $"{report.MedianFps:0.0} fps" : "—", "MEDIAN",
            accent: true));
        stats.Children.Add(MiniStat(report.HasFrames ? $"{report.Low1Fps:0.0} fps" : "—", "1% LOW"));
        stack.Children.Add(stats);

        var card = new Border
        {
            Style = (Style)FindResource("SessionCard"),
            Margin = new Thickness(0, 0, 12, 12),
            Focusable = true,
            Child = stack
        };
        card.MouseLeftButtonUp += (_, _) => OpenSession(report);
        AutomationProperties.SetName(card, report.HasFrames
            ? $"{report.PortName}, {report.StartedText}, average {report.AvgFps:0.0} fps, " +
              $"median {report.MedianFps:0.0} fps. Open the full report."
            : $"{report.PortName}, {report.StartedText}, no frame data. Open the full report.");
        // A pad reaches the card too: A opens it, and the ring shows where it is.
        card.KeyDown += (_, e) =>
        {
            if (e.Key is Key.Enter or Key.Space)
            {
                OpenSession(report);
                e.Handled = true;
            }
        };
        return card;
    }

    /// <summary>
    /// The frame-rate graph and its reference: the same block on a card and in a report, only taller.
    /// The median is drawn and labelled here, so a card never shows a graph without it.
    /// </summary>
    private UIElement FpsChartBlock(SessionReport report, bool compact)
    {
        if (report.Samples.Count < 2)
        {
            return new Border
            {
                Height = compact ? 86 : 128,
                Margin = new Thickness(0, 10, 0, 0),
                Background = Brush("Panel2Brush"),
                BorderBrush = Brush("LineBrush"),
                BorderThickness = new Thickness(1),
                CornerRadius = new CornerRadius(6),
                Child = new TextBlock
                {
                    Text = "No frame data in this session",
                    Style = (Style)FindResource("Meta"),
                    HorizontalAlignment = HorizontalAlignment.Center,
                    VerticalAlignment = VerticalAlignment.Center
                }
            };
        }

        var block = new StackPanel { Margin = new Thickness(0, compact ? 10 : 0, 0, 0) };
        var head = new DockPanel { Margin = new Thickness(0, 0, 0, 5) };
        head.Children.Add(TinyRight($"median {report.MedianFps:0.0} fps", "AccentBrush"));
        head.Children.Add(Tiny($"peak {report.Samples.Max(s => s.Fps):0.#} fps"));
        block.Children.Add(head);
        block.Children.Add(FpsChart(report, compact ? 64 : 190));

        if (compact) return block;

        var axis = new DockPanel { Margin = new Thickness(0, 6, 0, 0) };
        axis.Children.Add(TinyRight(SessionFormat.Clock(report.Seconds)));
        axis.Children.Add(Tiny("0:00"));
        block.Children.Add(axis);
        var marks = report.ShotSeconds.Count;
        if (marks > 0)
            block.Children.Add(Tiny(marks == 1
                ? "1 screenshot, marked on the timeline"
                : $"{marks} screenshots, marked on the timeline"));
        return block;
    }

    /// <summary>The session's own readings, with the median, average and 1% low drawn over them.</summary>
    private ChartSurface FpsChart(SessionReport report, double height)
    {
        var chart = new ChartSurface
        {
            Height = height,
            Max = Math.Max(10, report.Samples.Max(s => s.Fps) * 1.08),
            Stroke = Brush("AccentBrush").Color,
            Grid = Brush("LineBrush").Color,
            Reference = Brush("AccentBrush").Color,
            Average = Dim(Brush("TextBrush").Color, 120),
            Low = Dim(Brush("DangerBrush").Color, 150),
            Marks = report.ShotSeconds
        };
        chart.Plot(report.Samples.Select(s => (s.At, s.Fps)),
            Math.Max(report.Seconds, report.Samples[^1].At));
        return chart;
    }

    private static Color Dim(Color color, byte alpha) => Color.FromArgb(alpha, color.R, color.G, color.B);

    /// <summary>A chart's corner label, in the mono the figures use.</summary>
    private TextBlock Tiny(string text, string? colorKey = null) => new()
    {
        Text = text,
        Style = (Style)FindResource("Mono"),
        FontSize = 11,
        Foreground = Brush(colorKey ?? "MutedBrush"),
        TextWrapping = TextWrapping.NoWrap,
        VerticalAlignment = VerticalAlignment.Center
    };

    private TextBlock TinyRight(string text, string? colorKey = null)
    {
        var block = Tiny(text, colorKey);
        DockPanel.SetDock(block, Dock.Right);
        return block;
    }

    private UIElement MiniStat(string value, string label, bool accent = false)
    {
        var stack = new StackPanel { Margin = new Thickness(0, 0, 6, 0) };
        stack.Children.Add(new TextBlock
        {
            Text = value,
            Style = (Style)FindResource("Mono"),
            FontSize = 12.5,
            FontWeight = FontWeights.SemiBold,
            Foreground = Brush(accent ? "AccentBrush" : "TextBrush"),
            TextWrapping = TextWrapping.NoWrap,
            TextTrimming = TextTrimming.CharacterEllipsis
        });
        stack.Children.Add(new TextBlock
        {
            Text = label,
            Style = (Style)FindResource("ColHead"),
            FontSize = 11,
            Margin = new Thickness(0, 2, 0, 0)
        });
        return stack;
    }

    /// <summary>One session in full: the hero, the figures, then a graph for every series it kept.</summary>
    private void LoadSession(SessionReport report)
    {
        _sessionSelected = SessionKey(report);
        _metricGrid = null;
        SessionDetail.Children.Clear();

        var back = new Button
        {
            Style = (Style)FindResource("Secondary"),
            Content = "←  All sessions",
            HorizontalAlignment = HorizontalAlignment.Left,
            Padding = new Thickness(12, 6, 14, 6),
            FontWeight = FontWeights.SemiBold,
            Margin = new Thickness(0, 0, 0, 12)
        };
        back.Click += (_, _) => RefreshSessions();
        SessionDetail.Children.Add(back);

        var head = new DockPanel { Margin = new Thickness(0, 0, 0, 6) };
        var share = new Button
        {
            Style = (Style)FindResource("Secondary"),
            Content = "Share to the Vice Board",
            Padding = new Thickness(12, 6, 12, 6),
            VerticalAlignment = VerticalAlignment.Center
        };
        DockPanel.SetDock(share, Dock.Right);
        head.Children.Add(share);
        head.Children.Add(new TextBlock
        {
            Text = report.PortName,
            FontSize = 30,
            FontWeight = FontWeights.SemiBold,
            TextWrapping = TextWrapping.NoWrap,
            TextTrimming = TextTrimming.CharacterEllipsis,
            VerticalAlignment = VerticalAlignment.Center
        });
        SessionDetail.Children.Add(head);
        SessionDetail.Children.Add(Meta($"{report.StartedText} · played {report.DurationText} · build {report.Build}"));
        SessionDetail.Children.Add(Meta(report.Machine));

        var status = new TextBlock
        {
            Style = (Style)FindResource("Meta"),
            Margin = new Thickness(0, 6, 0, 0),
            TextWrapping = TextWrapping.Wrap
        };
        share.Click += (_, _) => ShareSession(report, share, status);
        SessionDetail.Children.Add(status);

        SessionDetail.Children.Add(StatBand(report));
        var compare = SessionCompareBand(report);
        if (compare is not null) SessionDetail.Children.Add(compare);

        // What the figures above do and do not cover, in one block under them.
        var caveats = new StackPanel { Margin = new Thickness(0, 8, 0, 0) };
        if (report.WholeSession)
            caveats.Children.Add(Muted("This session was shorter than the two-minute warm-up, " +
                                       "so every reading counts."));
        else if (report.SkipSeconds > 0)
            caveats.Children.Add(Muted($"The first {report.SkipSeconds / 60:0} minutes are left out of " +
                                       $"every figure above: {report.MeasuredSeconds / 60:0.#} minutes were measured."));
        if (!report.HasFrames)
            caveats.Children.Add(Muted("The launcher could not read the frames and this build did not print " +
                                       "frame times, so only the time, memory and notes are here."));
        if (caveats.Children.Count > 0) SessionDetail.Children.Add(caveats);

        if (report.Samples.Count > 1)
            SessionDetail.Children.Add(Section("FRAME RATE OVER THE SESSION",
                FpsChartBlock(report, compact: false),
                $"average {report.AvgFps:0.0} fps · the slowest 1% ran at {report.Low1Fps:0.0} fps"));

        // Every reading the machine kept gets its own graph, and only where the reading exists.
        if (report.SystemSamples.Count > 1)
        {
            var grid = new UniformGrid();
            _metricGrid = grid;
            var span = Math.Max(report.Seconds, report.SystemSamples[^1].At);

            void Add(string title, string colorKey, Func<SystemSample, double> pick, Func<double, string> format)
            {
                var values = report.SystemSamples.Select(pick).ToList();
                var peak = values.Max();
                if (peak <= 0) return;
                grid.Children.Add(MetricCard(title, colorKey, report.SystemSamples.Select(s => (s.At, pick(s))),
                    span, peak, values.Average(), format));
            }

            Add("CPU", "Chart1", s => s.Cpu, v => $"{v:0}%");
            Add("MEMORY", "Chart2", s => s.Ram, v => $"{v:0}%");
            Add("GPU MEMORY", "Chart4", s => s.Vram, v => $"{v:0.0} GB");

            if (grid.Children.Count > 0)
                SessionDetail.Children.Add(Section("MACHINE OVER THE SESSION", grid,
                    "Every five seconds while the port ran, each with its peak and average."));
        }
        else
        {
            SessionDetail.Children.Add(Section("MACHINE OVER THE SESSION",
                Muted("This session kept no machine readings; reports from older versions have none."), ""));
        }

        if (report.Bands.Count > 0 && report.Bands.Any(b => b.Seconds > 0))
        {
            var card = new StackPanel();
            card.Children.Add(BandBar(report.Bands));
            var legend = new WrapPanel { Margin = new Thickness(0, 9, 0, 0) };
            foreach (var band in report.Bands) legend.Children.Add(BandLegend(band));
            card.Children.Add(legend);
            var measured = report.Bands.Sum(b => b.Seconds);
            SessionDetail.Children.Add(Section("TIME IN EACH FRAME-RATE BAND", card,
                $"{SessionFormat.Duration(measured)} measured · a reading stands for the time until the next one."));
        }

        if (report.BuildNotes.Count > 0)
        {
            var notes = new StackPanel();
            foreach (var note in report.BuildNotes)
                notes.Children.Add(new TextBlock
                {
                    Text = "·  " + note,
                    Style = (Style)FindResource("Meta"),
                    TextWrapping = TextWrapping.Wrap,
                    Margin = new Thickness(0, 2, 0, 2)
                });
            SessionDetail.Children.Add(Section("WHAT THE RUN REPORTED", notes, ""));
        }

        if (report.Shots.Count > 0)
        {
            var shots = new WrapPanel { Margin = new Thickness(0, 4, 0, 0) };
            for (var i = 0; i < report.Shots.Count; i++)
            {
                var path = SessionStore.ShotPath(_settings, report.PortId, report.Shots[i]);
                if (!File.Exists(path)) continue;
                try
                {
                    var image = new Image
                    {
                        Source = new System.Windows.Media.Imaging.BitmapImage(new Uri(path)),
                        Width = 230,
                        Cursor = System.Windows.Input.Cursors.Hand
                    };
                    void OpenShot()
                    {
                        try { Process.Start(new ProcessStartInfo(path) { UseShellExecute = true }); } catch { }
                    }
                    image.MouseLeftButtonUp += (_, _) => OpenShot();
                    var content = new StackPanel();
                    content.Children.Add(image);
                    if (i < report.ShotSeconds.Count)
                        content.Children.Add(new TextBlock
                        {
                            Text = $"{SessionFormat.Clock(report.ShotSeconds[i])} into the session",
                            Style = (Style)FindResource("Meta"),
                            FontSize = 11,
                            Margin = new Thickness(2, 5, 0, 1)
                        });
                    var shotCard = new Border
                    {
                        Background = (Brush)FindResource("PanelBrush"),
                        BorderBrush = (Brush)FindResource("LineBrush"),
                        BorderThickness = new Thickness(1),
                        CornerRadius = new CornerRadius(8),
                        Padding = new Thickness(4),
                        Margin = new Thickness(0, 0, 8, 8),
                        Child = content,
                        Focusable = true,
                        Cursor = System.Windows.Input.Cursors.Hand
                    };
                    shotCard.MouseLeftButtonUp += (_, _) => OpenShot();
                    shotCard.KeyDown += (_, e) =>
                    {
                        if (e.Key is Key.Enter or Key.Space)
                        {
                            OpenShot();
                            e.Handled = true;
                        }
                    };
                    AutomationProperties.SetName(shotCard,
                        i < report.ShotSeconds.Count
                            ? $"Screenshot at {SessionFormat.Clock(report.ShotSeconds[i])}"
                            : $"Screenshot {i + 1}");
                    shots.Children.Add(shotCard);
                }
                catch { }
            }
            if (shots.Children.Count > 0)
                SessionDetail.Children.Add(Section("SCREENSHOTS", shots,
                    $"{report.Shots.Count} kept · one every {SessionShots.Words(_settings.SessionShotMinutes)} · marked on the frame-rate graph"));
        }

        UpdateSessionColumns();
    }

    /// <summary>The report's headline figures, with the median among them rather than below them.</summary>
    /// <summary>This run against the port's own runs, so each figure has context.</summary>
    private UIElement? SessionCompareBand(SessionReport report)
    {
        if (!report.HasFrames) return null;
        var runs = _sessions.Where(s => s.PortId == report.PortId && s.HasFrames).ToList();
        if (runs.Count < 2) return null;
        var avg = Weighted(runs, r => r.AvgFps);
        var low = Weighted(runs, r => r.Low1Fps);
        var median = Weighted(runs, r => r.MedianFps);

        var stack = new StackPanel();
        stack.Children.Add(new TextBlock
        {
            Text = $"THIS RUN VS {report.PortName.ToUpperInvariant()} · {runs.Count} RUNS",
            Style = (Style)FindResource("ColHead")
        });
        stack.Children.Add(Muted("The port's own runs, weighted by how long each lasted."));

        var grid = new UniformGrid { Columns = 3, Margin = new Thickness(0, 10, 0, 0) };
        void Cell(string label, double value, double baseValue)
        {
            var delta = value - baseValue;
            var box = new StackPanel { Margin = new Thickness(0, 0, 10, 0) };
            box.Children.Add(new TextBlock
            {
                Text = (delta >= 0 ? "+" : "") + delta.ToString("0.0") + " fps",
                Style = (Style)FindResource("Mono"),
                FontSize = 19,
                FontWeight = FontWeights.SemiBold,
                Foreground = Brush(delta >= 0 ? "SuccessBrush" : "DangerBrush")
            });
            box.Children.Add(new TextBlock
            {
                Text = label,
                Style = (Style)FindResource("ColHead"),
                Margin = new Thickness(0, 2, 0, 0)
            });
            box.Children.Add(Muted($"run {value:0.0} · port {baseValue:0.0}"));
            grid.Children.Add(box);
        }
        Cell("AVERAGE", report.AvgFps, avg);
        Cell("1% LOW", report.Low1Fps, low);
        Cell("MEDIAN", report.MedianFps, median);
        stack.Children.Add(grid);

        return new Border
        {
            Style = (Style)FindResource("StaticCard"),
            Padding = new Thickness(14),
            Margin = new Thickness(0, 8, 0, 0),
            Child = stack
        };
    }

    private UIElement StatBand(SessionReport report)    {
        var big = new UniformGrid { Columns = 5 };
        big.Children.Add(StatCell(report.HasFrames ? $"{report.AvgFps:0.0} fps" : "—", "AVERAGE"));
        big.Children.Add(StatCell(report.HasFrames ? $"{report.MedianFps:0.0} fps" : "—", "MEDIAN", accent: true));
        big.Children.Add(StatCell(report.HasFrames ? $"{report.Low5Fps:0.0} fps" : "—", "5% LOW"));
        big.Children.Add(StatCell(report.HasFrames ? $"{report.Low1Fps:0.0} fps" : "—", "1% LOW"));
        big.Children.Add(StatCell(report.Frames > 0 ? report.Frames.ToString("N0") : "—", "FRAMES"));

        var small = new UniformGrid { Columns = 5, Margin = new Thickness(0, 13, 0, 0) };
        small.Children.Add(FactCell(report.DurationText, "TIME PLAYED"));
        small.Children.Add(FactCell(report.PeakWorkingSet > 0 ? report.PeakMemoryText : "—", "PEAK MEMORY"));
        small.Children.Add(FactCell(report.PeakRamPercent > 0 ? $"{report.PeakRamPercent:0.0}%" : "—", "PEAK RAM"));
        small.Children.Add(FactCell(report.PeakVramGb > 0 ? $"{report.PeakVramGb:0.0} GB" : "—", "PEAK VRAM"));
        small.Children.Add(FactCell(report.AvgCpuPercent > 0 ? $"{report.AvgCpuPercent:0.0}%" : "—", "AVERAGE CPU"));

        var stack = new StackPanel();
        stack.Children.Add(big);
        stack.Children.Add(new Border { Style = (Style)FindResource("Divider"), Margin = new Thickness(0, 12, 0, 10) });
        stack.Children.Add(small);
        return new Border
        {
            Background = (Brush)FindResource("PanelBrush"),
            BorderBrush = (Brush)FindResource("LineBrush"),
            BorderThickness = new Thickness(1),
            CornerRadius = new CornerRadius(10),
            Padding = new Thickness(16, 14, 16, 14),
            Margin = new Thickness(0, 16, 0, 0),
            Child = stack
        };
    }

    private UIElement StatCell(string value, string label, bool accent = false)
    {
        var stack = new StackPanel { Margin = new Thickness(0, 0, 12, 0) };
        stack.Children.Add(new TextBlock
        {
            Text = value,
            Style = (Style)FindResource("Mono"),
            FontSize = 24,
            Foreground = Brush(accent ? "AccentBrush" : "TextBrush"),
            TextWrapping = TextWrapping.NoWrap,
            TextTrimming = TextTrimming.CharacterEllipsis
        });
        stack.Children.Add(new TextBlock
        {
            Text = label,
            Style = (Style)FindResource("ColHead"),
            FontSize = 11,
            Margin = new Thickness(0, 3, 0, 0)
        });
        return stack;
    }

    private UIElement FactCell(string value, string label)
    {
        var stack = new StackPanel { Margin = new Thickness(0, 0, 12, 0) };
        stack.Children.Add(new TextBlock
        {
            Text = value,
            Style = (Style)FindResource("Mono"),
            FontSize = 13,
            TextWrapping = TextWrapping.NoWrap,
            TextTrimming = TextTrimming.CharacterEllipsis
        });
        stack.Children.Add(new TextBlock
        {
            Text = label,
            Style = (Style)FindResource("ColHead"),
            FontSize = 11,
            Margin = new Thickness(0, 2, 0, 0)
        });
        return stack;
    }

    /// <summary>One metric over the session: its own graph, with its peak and average above it.</summary>
    private UIElement MetricCard(string title, string colorKey, IEnumerable<(double At, double Value)> points,
        double atMax, double peak, double average, Func<double, string> format)
    {
        var stack = new StackPanel();
        var head = new DockPanel();
        head.Children.Add(TinyRight($"peak {format(peak)} · avg {format(average)}"));
        head.Children.Add(new TextBlock { Text = title, Style = (Style)FindResource("ColHead") });
        stack.Children.Add(head);

        var chart = new ChartSurface
        {
            Height = 92,
            Margin = new Thickness(0, 7, 0, 0),
            Max = Math.Max(1, peak * 1.12),
            Stroke = Brush(colorKey).Color,
            Grid = Brush("LineBrush").Color,
            Reference = Dim(Brush("TextBrush").Color, 240)
        };
        chart.Plot(points, atMax, median: average);
        stack.Children.Add(chart);

        return new Border { Style = (Style)FindResource("StatCard"), Child = stack };
    }

    /// <summary>The measured time as one bar, so the shares visibly add up to the whole session.</summary>
    private UIElement BandBar(IReadOnlyList<SessionBand> bands)
    {
        var grid = new Grid { Height = 12 };
        var shown = bands.Where(b => b.Percent > 0.05).ToList();
        foreach (var band in shown)
            grid.ColumnDefinitions.Add(new ColumnDefinition
            {
                Width = new GridLength(Math.Max(0.05, band.Percent), GridUnitType.Star)
            });
        for (var i = 0; i < shown.Count; i++)
        {
            var segment = new Border
            {
                Background = Brush(BandColor(shown[i].Label)),
                CornerRadius = new CornerRadius(2),
                Margin = new Thickness(0, 0, i < shown.Count - 1 ? 2 : 0, 0)
            };
            Grid.SetColumn(segment, i);
            grid.Children.Add(segment);
        }
        return grid;
    }

    private UIElement BandLegend(SessionBand band)
    {
        var row = new StackPanel { Orientation = Orientation.Horizontal, Margin = new Thickness(0, 4, 20, 0) };
        row.Children.Add(new Border
        {
            Width = 7,
            Height = 7,
            CornerRadius = new CornerRadius(3.5),
            Background = Brush(BandColor(band.Label)),
            VerticalAlignment = VerticalAlignment.Center,
            Margin = new Thickness(0, 0, 6, 0)
        });
        row.Children.Add(Tiny($"{band.Label} fps", "TextBrush"));
        row.Children.Add(new TextBlock
        {
            Text = $"  {band.Seconds:0.#} s · {band.Percent:0.#}%",
            Style = (Style)FindResource("Mono"),
            FontSize = 11,
            Foreground = Brush("MutedBrush"),
            VerticalAlignment = VerticalAlignment.Center
        });
        return row;
    }

    private void ShareSession(SessionReport report, Button button, TextBlock status)
    {
        // Port reports are anonymous only. With sharing off there is no install for the board to
        // count, and nothing should leave the PC under a setting the player turned away from.
        if (!BoardClient.CanShare(_settings))
        {
            var answer = Dialog.YesNo(this, "Anonymous sharing is off",
                "Port reports are anonymous only. Turn on anonymous sharing and send this one?\n\n" +
                "It sends a random install id, this machine's GPU, CPU and RAM, the launcher version " +
                "and the session's numbers. No account, name, file path, save or game folder is sent.",
                yes: "Send it", no: "Cancel");
            if (!answer) return;
            _settings.ShareData = true;
            PortStore.SaveSettings(_settings);
            BoardClient.InstallId(_settings);
            BoardClient.Start(_settings);
        }

        var window = new ShareSessionWindow(_settings, report) { Owner = this };
        window.ShowDialog();
        if (!window.Shared) return;
        status.Text = window.ResultMessage;
        button.Content = "Shared";
    }

    private UIElement Section(string title, UIElement content, string? sub)
    {
        var stack = new StackPanel();
        stack.Children.Add(new TextBlock
        {
            Text = title,
            Style = (Style)FindResource("ColHead"),
            Margin = new Thickness(0, 0, 0, 2)
        });
        if (!string.IsNullOrWhiteSpace(sub)) stack.Children.Add(Muted(sub!));
        stack.Children.Add(new Border
        {
            Background = (Brush)FindResource("PanelBrush"),
            BorderBrush = (Brush)FindResource("LineBrush"),
            BorderThickness = new Thickness(1),
            CornerRadius = new CornerRadius(10),
            Padding = new Thickness(14, 10, 14, 10),
            Margin = new Thickness(0, 8, 0, 0),
            Child = content
        });
        var outer = new StackPanel { Margin = new Thickness(0, 20, 0, 0) };
        outer.Children.Add(stack);
        return outer;
    }

    private static string BandColor(string label) => label switch
    {
        "<15" => "DangerBrush",
        "15-20" => "WarnBrush",
        "20-25" or "25-30" => "AccentBrush",
        _ => "SuccessBrush"
    };

    private TextBlock Heading(string text) => new()
    {
        Text = text,
        FontSize = 30,
        FontWeight = FontWeights.SemiBold,
        TextWrapping = TextWrapping.Wrap
    };

    private TextBlock Meta(string text) => new()
    {
        Text = text,
        Style = (Style)FindResource("Meta"),
        Margin = new Thickness(0, 2, 0, 0),
        TextWrapping = TextWrapping.Wrap
    };

    // ---------------------------------------------------------------- play screen

    private PortRow? RowById(string id) =>
        _rows.FirstOrDefault(r => string.Equals(r.Effort.Id, id, StringComparison.OrdinalIgnoreCase));

    /// <summary>The Play screen: last port played, the favorite beside it, and the two before it.</summary>
    /// <summary>Draw the last front screen at once; the tracker replaces it when it answers.</summary>
    private void ApplyCachedPlay()
    {
        if (PlayTitle is null) return;
        var cached = PlayCache.Load();
        if (cached is null || string.IsNullOrWhiteSpace(cached.Title)) return;

        PlayEyebrow.Text = cached.Eyebrow;
        PlayTitle.Text = cached.Title;
        PlayStatus.Text = cached.Status;
        PlayHint.Text = cached.Hint;
        SetButtonText(PlayNowButton, cached.Button);
        PlayNowButton.IsEnabled = false;
        PlayNowButton.ToolTip = "Reading the tracker; this is the last screen it drew.";
        PlayStatFit.Text = cached.Fit;
        PlayStatBoard.Text = cached.Board;
        PlayStatLast.Text = cached.Last;
        PlayStatTime.Text = cached.Time;
        PlayRepoButton.Visibility = cached.RepoVisible ? Visibility.Visible : Visibility.Collapsed;
        PlayRepoButton.IsEnabled = false;
    }

    private void RefreshPlay()
    {
        if (PlayTitle is null) return;

        _ = LoadHistoryAsync();
        _ = LoadWhatsNewAsync();

        var recent = _settings.RecentPorts ?? new List<string>();
        var lastPlayed = recent.Select(RowById).FirstOrDefault(r => r is not null);
        _playRow = lastPlayed
                   ?? _rows.Where(r => r.IsInstalled)
                       .OrderByDescending(r => r.Effort.Fit)
                       .ThenByDescending(r => r.Effort.Percent)
                       .FirstOrDefault()
                   ?? _rows.OrderByDescending(r => r.Effort.Fit).FirstOrDefault();

        if (_playRow is null)
        {
            PlayEyebrow.Text = _playError.Length > 0 ? "PORTWATCH UNAVAILABLE" : "NO PORTS YET";
            PlayTitle.Text = _playError.Length > 0 ? "Could not read PortWatch" : "Reading the trackers";
            PlayStatus.Text = _playError.Length > 0
                ? "Check your connection, then press Retry."
                : "The list appears here as soon as it arrives.";
            PlayHint.Text = _playError.Length > 0 ? _playError : "";
            SetButtonText(PlayNowButton, _playError.Length > 0 ? "Retry" : "Play");
            PlayNowButton.IsEnabled = _playError.Length > 0;
            PlayRepoButton.Visibility = Visibility.Collapsed;
            PlayStatFit.Text = PlayStatBoard.Text = PlayStatLast.Text = PlayStatTime.Text = "\u2014";
            BuildQuickPlay();
            BuildRecentTiles();
            return;
        }

        PlayNowButton.IsEnabled = true;

        var e = _playRow.Effort;
        var state = PortStore.LoadState(_settings, e.Id);

        PlayEyebrow.Text = string.Equals(recent.FirstOrDefault(), e.Id, StringComparison.OrdinalIgnoreCase)
            ? "LAST PLAYED"
            : _playRow.IsInstalled ? "READY TO PLAY" : "RECOMMENDED FOR YOUR PC";
        PlayTitle.Text = e.Name;

        var facts = new List<string>();
        facts.Add(state.IsReady ? "Installed" : "Not installed");
        if (e.Percent > 0) facts.Add($"{e.Percent:0}% built");
        if (e.BoardVerdict > 0) facts.Add($"{e.BoardVerdict:0.0} on the board");
        if (e.BoardReviews > 0) facts.Add($"{e.BoardReviews} reviews");
        PlayStatus.Text = string.Join("   \u00b7   ", facts);

        var canRun = _playRow.IsInstalled;
        SetButtonText(PlayNowButton, e.RepoGone ? "Open project" : e.Private ? "Private build"
            : canRun ? "Play " + e.Name : "Install " + e.Name);
        if (e.Private)
        {
            PlayNowButton.IsEnabled = false;
            PlayHint.Text = "This build is private: the author has not published it, so there is nothing "
                            + "to install or launch.";
        }
        else
        {
            PlayHint.Text = canRun
                ? "Starts with the flags the port's own documentation gives. Settings and saves stay put."
                : "Installs into your ports folder and links the game files, never copies them.";
        }

        PlayStatFit.Text = e.Fit > 0 ? e.Fit + " / 100" : "\u2014";
        PlayStatBoard.Text = e.BoardVerdict > 0 ? $"{e.BoardVerdict:0.0} / 5" : "\u2014";
        PlayStatLast.Text = state.LastRunUtc is null ? "never" : Ago(state.LastRunUtc.Value);
        PlayStatTime.Text = state.PlaytimeText;
        PlayRepoButton.Visibility = RepoUrl(_playRow) is null ? Visibility.Collapsed : Visibility.Visible;
        PlayRepoButton.IsEnabled = true;

        BuildQuickPlay();
        BuildRecentTiles();

        PlayCache.Save(new PlaySnapshot
        {
            PortId = e.Id,
            Eyebrow = PlayEyebrow.Text,
            Title = PlayTitle.Text,
            Status = PlayStatus.Text,
            Hint = PlayHint.Text,
            Button = PlayNowButton.Content is TextBlock buttonText ? buttonText.Text
                : PlayNowButton.Content as string ?? "",
            Fit = PlayStatFit.Text,
            Board = PlayStatBoard.Text,
            Last = PlayStatLast.Text,
            Time = PlayStatTime.Text,
            RepoVisible = PlayRepoButton.Visibility == Visibility.Visible
        });
    }


    // ---------------------------------------------------------------- board activity

    private async Task LoadHistoryAsync()
    {
        if ((DateTime.UtcNow - _historyAt).TotalSeconds < 60 || _historyFetching) return;
        _historyFetching = true;
        try
        {
            var history = await BoardClient.HistoryAsync(_settings, 48);
            if (history is null)
            {
                ActivityLine.Text = "the board cannot be reached right now";
                return;
            }
            _history = history;
            _historyAt = DateTime.UtcNow;
            ActivityLine.Text = $"{history.LastOnline} online   ·   {history.LastPlaying} playing   ·   peak {history.PeakOnline}";
            DrawActivity();
            BuildTrending(history.Trending);
        }
        finally
        {
            _historyFetching = false;
        }
    }


    /// <summary>Up to three ports gaining players over the last day; click one to open it.</summary>
    private void BuildTrending(IReadOnlyList<BoardTrend> trends)
    {
        _trends = trends;
        BuildQuickPlay();
        TrendingList.Children.Clear();
        if (trends.Count == 0)
        {
            TrendingList.Children.Add(new TextBlock
            {
                Text = "No port is gaining players over the last day.",
                Style = (Style)FindResource("Meta"),
                FontSize = 11
            });
            return;
        }

        foreach (var trend in trends)
        {
            var line = new Button
            {
                Style = (Style)FindResource("TableRow"),
                Padding = new Thickness(8, 5, 8, 5),
                Margin = new Thickness(0, 0, 0, 2),
                Tag = trend.Id,
                ToolTip = $"Open {trend.Name} in Ports"
            };
            var grid = new Grid();
            grid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
            grid.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });

            grid.Children.Add(new TextBlock { Text = trend.Name, FontSize = 12, FontWeight = FontWeights.SemiBold });
            var delta = new TextBlock
            {
                Text = $"+{trend.Delta} playing  ·  {trend.Playing} now",
                Style = (Style)FindResource("Mono"),
                FontSize = 11,
                Foreground = Brush("SuccessBrush"),
                VerticalAlignment = VerticalAlignment.Center,
                Margin = new Thickness(12, 0, 2, 0)
            };
            Grid.SetColumn(delta, 1);
            grid.Children.Add(delta);

            line.Content = grid;
            AutomationProperties.SetName(line, $"Open {trend.Name} in Ports, +{trend.Delta} playing");
            line.Click += (_, _) =>
            {
                var row = RowById(trend.Id);
                if (row is null) return;
                if (!MatchesFilter(row))
                {
                    SearchBox.Text = "";
                    FilterAll.IsChecked = true;
                }
                PortList.SelectedItem = row;
                SelectTab("ports");
            };
            TrendingList.Children.Add(line);
        }
    }

    private void ActivityChart_SizeChanged(object sender, SizeChangedEventArgs e) => DrawActivity();

    /// <summary>Two thin lines, no axes: online in the accent, playing in pink, over the last 48 hours.</summary>
    private void DrawActivity()
    {
        if (ActivityChart is null) return;
        ActivityChart.Children.Clear();
        var width = ActivityChart.ActualWidth;
        var height = ActivityChart.ActualHeight;
        if (width < 30 || height < 20 || _history is null) return;

        var peak = Math.Max(4, _history.PeakOnline);
        for (var i = 1; i <= 2; i++)
        {
            var rule = new System.Windows.Shapes.Rectangle
            {
                Width = width,
                Height = 1,
                Fill = Brush("ChartGridBrush")
            };
            Canvas.SetTop(rule, height * i / 3.0);
            ActivityChart.Children.Add(rule);
        }

        DrawSeries(_history.Online, width, height, peak, Brush("AccentBrush"), 1.6);
        DrawSeries(_history.Playing, width, height, peak, Brush("ChartPinkBrush"), 1.2);
    }

    private void DrawSeries(IReadOnlyList<int?> values, double width, double height, int peak,
                            Brush brush, double thickness)
    {
        var count = values.Count;
        if (count < 2) return;

        System.Windows.Shapes.Polyline? line = null;
        for (var i = 0; i < count; i++)
        {
            var value = values[i];
            if (value is null)
            {
                line = null;
                continue;
            }
            var point = new Point(i / (double)(count - 1) * width, height - 4 - value.Value / (double)peak * (height - 8));
            if (line is null)
            {
                line = new System.Windows.Shapes.Polyline { Stroke = brush, StrokeThickness = thickness, StrokeLineJoin = PenLineJoin.Round };
                ActivityChart.Children.Add(line);
            }
            line.Points.Add(point);
        }
    }


    /// <summary>A button whose label trims instead of stretching the whole Play screen.</summary>
    private static void SetButtonText(Button button, string text)
    {
        button.Content = new TextBlock
        {
            Text = text,
            TextTrimming = TextTrimming.CharacterEllipsis,
            TextWrapping = TextWrapping.NoWrap,
            MaxWidth = 420
        };
        button.ToolTip = text;
    }

    /// <summary>Four single-click tiles: continue, best fit, pinned, trending, then whichever fits.</summary>
    private void BuildQuickPlay()
    {
        if (QuickPlayGrid is null) return;
        QuickPlayGrid.Children.Clear();

        var used = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
        var tiles = new List<(string Kicker, PortRow Row)>();
        var usable = _rows.Where(r => RecipeStore.HasRecipe(r.Effort.Id)
                                      || !string.IsNullOrWhiteSpace(r.Effort.Repo)).ToList();

        void Take(string kicker, PortRow? row)
        {
            if (row is null || !used.Add(row.Effort.Id)) return;
            tiles.Add((kicker, row));
        }

        Take("BEST FOR YOUR PC", usable.Where(r => !used.Contains(r.Effort.Id) && !ReferenceEquals(r, _playRow))
                                      .Where(r => r.IsInstalled)
                                      .OrderByDescending(r => r.Effort.Fit)
                                      .FirstOrDefault()
                                  ?? usable.Where(r => !used.Contains(r.Effort.Id) && !ReferenceEquals(r, _playRow))
                                      .OrderByDescending(r => r.Effort.Fit)
                                      .FirstOrDefault());
        var fav = string.IsNullOrWhiteSpace(_settings.FavoritePort) ? null : RowById(_settings.FavoritePort!);
        Take("PINNED", ReferenceEquals(fav, _playRow) ? null : fav);
        Take("TRENDING NOW", _trends.Select(t => RowById(t.Id))
                                    .FirstOrDefault(r => r is not null && usable.Contains(r)));

        foreach (var row in usable.Where(r => !used.Contains(r.Effort.Id) && !ReferenceEquals(r, _playRow))
                                 .OrderByDescending(r => r.IsInstalled)
                                 .ThenByDescending(r => r.Effort.Fit))
        {
            if (tiles.Count >= 4) break;
            Take("MORE TO PLAY", row);
        }

        if (tiles.Count == 0)
        {
            QuickPlayGrid.Columns = 1;
            QuickPlayGrid.Children.Add(new TextBlock
            {
                Text = _playError.Length > 0
                    ? "Could not read PortWatch: " + _playError + " Press Retry to try again."
                    : "No ports yet. They appear here once the trackers answer.",
                Style = (Style)FindResource("Meta"),
                FontSize = 11,
                Margin = new Thickness(2, 8, 0, 0),
                TextWrapping = TextWrapping.Wrap
            });
            return;
        }

        QuickPlayGrid.Columns = Math.Clamp(tiles.Count, 1, 4);
        for (var i = 0; i < tiles.Count; i++)
        {
            var (kicker, row) = tiles[i];
            var state = PortStore.LoadState(_settings, row.Effort.Id);
            var trend = _trends.FirstOrDefault(t => string.Equals(t.Id, row.Effort.Id, StringComparison.OrdinalIgnoreCase));
            var meta = (state.IsReady ? "Installed" : "Not installed")
                       + (row.Effort.Fit > 0 ? $"   ·   fit {row.Effort.Fit}" : "")
                       + (trend is { Delta: > 0 } ? $"   ·   +{trend.Delta} playing" : "");

            var stack = new StackPanel();
            stack.Children.Add(new TextBlock { Text = kicker, Style = (Style)FindResource("ColHead"), FontSize = 11 });
            stack.Children.Add(new TextBlock
            {
                Text = row.Effort.Name,
                FontSize = 14,
                FontWeight = FontWeights.SemiBold,
                Margin = new Thickness(0, 5, 0, 0),
                TextTrimming = TextTrimming.CharacterEllipsis
            });
            stack.Children.Add(new TextBlock
            {
                Text = meta,
                Style = (Style)FindResource("Meta"),
                FontSize = 11,
                Margin = new Thickness(0, 3, 0, 0),
                TextTrimming = TextTrimming.CharacterEllipsis
            });
            stack.Children.Add(new TextBlock
            {
                Text = "Open in Ports",
                FontSize = 11.5,
                FontWeight = FontWeights.SemiBold,
                Foreground = Brush("AccentBrush"),
                Margin = new Thickness(0, 9, 0, 0)
            });

            var tile = new Button
            {
                Style = (Style)FindResource("PlayTile"),
                Content = stack,
                Margin = new Thickness(0, 0, i == tiles.Count - 1 ? 0 : 9, 0),
                Tag = row,
                MinWidth = 0,
                ToolTip = "Open " + row.Effort.Name + " in the ports list: install state and every action"
            };
            AutomationProperties.SetName(tile, "Open " + row.Effort.Name + " in Ports");
            tile.Click += QuickPlay_Click;
            QuickPlayGrid.Children.Add(tile);
        }
    }

    private void QuickPlay_Click(object sender, RoutedEventArgs e)
    {
        if (sender is Button { Tag: PortRow row }) ShowInPorts(row);
    }

    /// <summary>
    /// A tile on Play is a way into the port, not a blind install: it opens the Ports list on that
    /// port, where the install state, the Install/Play button and everything else are visible.
    /// </summary>
    private void ShowInPorts(PortRow row)
    {
        if (!_rows.Contains(row)) return;

        if (!_visible.Contains(row))
        {
            if (SearchBox.Text.Length > 0) SearchBox.Text = "";
            FilterAll.IsChecked = true;
            RefreshVisible();
        }

        SelectTab("ports");
        PortList.SelectedItem = row;
        PortList.ScrollIntoView(row);
    }

    /// <summary>Three tiles for the ports played before the one on the hero.</summary>
    private void BuildRecentTiles()
    {
        if (RecentTiles is null) return;
        RecentTiles.Children.Clear();

        var rows = (_settings.RecentPorts ?? new List<string>())
            .Select(RowById)
            .Where(r => r is not null && !ReferenceEquals(r, _playRow)
                        && (RecipeStore.HasRecipe(r.Effort.Id) || !string.IsNullOrWhiteSpace(r.Effort.Repo)))
            .Take(3)
            .ToList();

        if (rows.Count == 0)
        {
            RecentTiles.Children.Add(new TextBlock
            {
                Text = "Nothing else yet. Play another port and it lands here.",
                Style = (Style)FindResource("Meta"),
                FontSize = 11,
                Margin = new Thickness(2, 6, 0, 0)
            });
            return;
        }

        foreach (var row in rows)
        {
            var item = row!;
            var state = PortStore.LoadState(_settings, item.Effort.Id);
            var stack = new StackPanel();
            stack.Children.Add(new TextBlock
            {
                Text = item.Effort.Name,
                FontSize = 13,
                FontWeight = FontWeights.SemiBold,
                TextTrimming = TextTrimming.CharacterEllipsis
            });
            stack.Children.Add(new TextBlock
            {
                Text = (state.IsReady ? "Installed" : "Not installed")
                       + (state.LastRunUtc is null ? "" : "   ·   " + Ago(state.LastRunUtc.Value)),
                Style = (Style)FindResource("Meta"),
                FontSize = 11,
                Margin = new Thickness(0, 3, 0, 0)
            });
            stack.Children.Add(new TextBlock
            {
                Text = "Open in Ports",
                FontSize = 11,
                FontWeight = FontWeights.SemiBold,
                Foreground = Brush("AccentBrush"),
                Margin = new Thickness(0, 8, 0, 0)
            });

            var tile = new Button
            {
                Style = (Style)FindResource("PlayTile"),
                Content = stack,
                Width = 220,
                Margin = new Thickness(0, 0, 9, 0),
                Tag = row,
                ToolTip = "Open " + item.Effort.Name + " in the ports list: install state and every action"
            };
            AutomationProperties.SetName(tile, "Open " + item.Effort.Name + " in Ports");
            tile.Click += QuickPlay_Click;
            RecentTiles.Children.Add(tile);
        }
    }

    private DateTime _notesAt;
    private bool _notesBusy;

    private async Task LoadWhatsNewAsync()
    {
        if (_notesBusy || DateTime.UtcNow - _notesAt < TimeSpan.FromMinutes(30)) return;
        _notesAt = DateTime.UtcNow;
        _notesBusy = true;
        try
        {
            var notes = await ReleaseNotes.GetAsync(CancellationToken.None);
            BuildWhatsNew(notes);
        }
        catch (Exception ex)
        {
            DebugLog.Write("releases", "could not read the notes: " + ex.Message);
            WhatsNewSection.Visibility = Visibility.Collapsed;
        }
        finally
        {
            _notesBusy = false;
        }
    }

    private void BuildWhatsNew(IReadOnlyList<ReleaseNote> notes)
    {
        if (WhatsNewList is null) return;
        WhatsNewList.Children.Clear();
        if (notes.Count == 0)
        {
            WhatsNewSection.Visibility = Visibility.Collapsed;
            return;
        }

        WhatsNewSection.Visibility = Visibility.Visible;
        for (var i = 0; i < notes.Count && i < 4; i++)
        {
            var note = notes[i];
            var header = new Grid { Margin = new Thickness(2, 2, 2, 2) };
            header.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
            header.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
            header.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });

            header.Children.Add(new TextBlock
            {
                Text = note.Tag,
                Style = (Style)FindResource("Mono"),
                FontSize = 11,
                Foreground = Brush("AccentBrush"),
                VerticalAlignment = VerticalAlignment.Center,
                Margin = new Thickness(0, 0, 12, 0)
            });
            var title = new TextBlock
            {
                Text = note.Name,
                FontSize = 12.5,
                FontWeight = FontWeights.SemiBold,
                TextTrimming = TextTrimming.CharacterEllipsis,
                VerticalAlignment = VerticalAlignment.Center
            };
            Grid.SetColumn(title, 1);
            header.Children.Add(title);
            var date = new TextBlock
            {
                Text = note.Published is null ? "" : "· " + note.Published.Value.ToLocalTime().ToString("d MMM yyyy"),
                Style = (Style)FindResource("Meta"),
                FontSize = 11,
                VerticalAlignment = VerticalAlignment.Center,
                Margin = new Thickness(10, 0, 0, 0)
            };
            Grid.SetColumn(date, 2);
            header.Children.Add(date);

            var body = new StackPanel { Margin = new Thickness(2, 6, 2, 8) };
            body.Children.Add(Markdown.View(
                string.IsNullOrWhiteSpace(note.Body) ? "No release notes were published." : note.Body, 980));
            var open = new Button
            {
                Style = (Style)FindResource("Ghost"),
                Content = "Open on GitHub ↗",
                FontSize = 11,
                HorizontalAlignment = HorizontalAlignment.Left,
                Padding = new Thickness(0, 4, 0, 0),
                Tag = note.Url
            };
            open.Click += (_, _) => OpenPath((string)open.Tag);
            body.Children.Add(open);

            // A themed header + body, matching the GTK revealer rather than the system Expander.
            var headButton = new Button
            {
                Style = (Style)FindResource("TableRow"),
                Content = header,
                Padding = new Thickness(8, 6, 8, 6),
                HorizontalContentAlignment = HorizontalAlignment.Stretch,
                Tag = body
            };
            body.Visibility = i == 0 ? Visibility.Visible : Visibility.Collapsed;
            headButton.Click += (_, _) =>
            {
                body.Visibility = body.Visibility == Visibility.Visible ? Visibility.Collapsed : Visibility.Visible;
            };
            var noteRow = new StackPanel { Margin = new Thickness(0, 0, 0, 6) };
            noteRow.Children.Add(headButton);
            noteRow.Children.Add(body);
            WhatsNewList.Children.Add(noteRow);
        }
    }

    private void AllReleases_Click(object sender, RoutedEventArgs e) => OpenPath(ReleaseNotes.AllUrl);

    private void PlayNow_Click(object sender, RoutedEventArgs e)
    {
        if (_playRow is null)
        {
            if (_playError.Length > 0) _ = LoadPortsAsync(true, notify: true);
            else SelectTab("ports");
            return;
        }
        PlayPort(_playRow);
    }

    private void PlayRepo_Click(object sender, RoutedEventArgs e)
    {
        var url = RepoUrl(_playRow);
        if (url is not null) OpenPath(url);
    }

    /// <summary>The page the GitHub button opens: the recipe's homepage, else its repository.</summary>
    /// <summary>A repository as a web address: github owner/name, or host/owner/name on another forge.</summary>
    private static string RepoWeb(string repo)
    {
        repo = (repo ?? "").Trim();
        if (repo.Length == 0) return "";
        if (repo.Contains("://")) return repo;
        var parts = repo.Split('/');
        return parts.Length >= 3 && parts[0].Contains('.') ? "https://" + repo : "https://github.com/" + repo;
    }

    private static string? RepoUrl(PortRow? row)
    {
        if (row is null) return null;
        var url = "";
        try
        {
            if (RecipeStore.HasRecipe(row.Effort.Id)) url = RecipeStore.Load(row.Effort.Id).WebUrl;
        }
        catch
        {
            // a broken recipe still has the effort's own link
        }
        if (string.IsNullOrWhiteSpace(url)) url = row.Effort.Repo;
        if (string.IsNullOrWhiteSpace(url)) return null;
        url = RepoWeb(url);
        return url.Length > 0 ? url : null;
    }

    /// <summary>Load the port, then run the same install-or-launch path the card uses.</summary>
    private async void PlayPort(PortRow row)
    {
        if (!ReferenceEquals(PortList.SelectedItem, row)) PortList.SelectedItem = row;
        LoadPort(row);
        await PrimaryInstallOrLaunch();
    }

    private void NoteRun(string id)
    {
        _settings.RecentPorts ??= new List<string>();
        _settings.RecentPorts.RemoveAll(x => string.Equals(x, id, StringComparison.OrdinalIgnoreCase));
        _settings.RecentPorts.Insert(0, id);
        while (_settings.RecentPorts.Count > 4) _settings.RecentPorts.RemoveAt(4);
        PortStore.SaveSettings(_settings);
        if (IsLoaded) RefreshPlay();
    }

    private void ToggleFavorite(string id)
    {
        _settings.FavoritePort = string.Equals(_settings.FavoritePort, id, StringComparison.OrdinalIgnoreCase)
            ? null : id;
        PortStore.SaveSettings(_settings);
        BuildDetail();
        RefreshPlay();
    }

    private void ShowSettingsPage()
    {
        if (_settingsPage is not null) return;
        try
        {
            var page = new SettingsWindow(_settings, _rig, _scan, ApplyGameFolder, ApplyPortsFolder);
            page.ThemeChanged = name =>
            {
                ApplyTheme(name);
                ApplyWindowTheme();
                if (_effort is not null) BuildDetail();
            };
            page.DecorationsChanged = ApplyFestive;
            page.MotionChanged = ApplyMotion;
            page.CheckNow = async () => await LoadPortsAsync(true, notify: true);
                page.McpChanged = () => ApplyMcp();
            page.GpuChanged = () =>
            {
                ApplySelectedGpu();
                if (_effort is not null) BuildDetail();
                PortList.Items.Refresh();
            };
            page.SourcesChanged = () => _ = LoadPortsAsync(true, notify: false);

            // The settings window's own content becomes the tab: same controls, same handlers,
            // no second window. Its footer only closed the dialog, so it goes.
            if (page.Content is UIElement content)
            {
                page.Content = null;
                SettingsHost.Content = content;
            }
            if (page.DoneButton is not null)
            {
                page.DoneButton.Click += (_, _) => SelectTab("play");
                if (page.DoneButton.Parent is FrameworkElement footer) footer.Visibility = Visibility.Collapsed;
            }
            _settingsPage = page;
            page.RefreshMcpStatus(_mcpServer?.Running == true);
        }
        catch (Exception ex)
        {
            StatusText.Text = "Settings could not open: " + ex.Message;
        }
    }

    // ---------------------------------------------------------------- selection

    private void PortList_SelectionChanged(object sender, SelectionChangedEventArgs e)
    {
        // Sorting and refilling move rows about; those intermediate selections are not the user.
        if (_restoring) return;
        if (PortList.SelectedItem is not PortRow row) return;

        LoadPort(row);
    }

    /// <summary>The card always follows the row, whether the event fired or a reload picked it.</summary>
    private void LoadPort(PortRow row)
    {
        try
        {
            _row = row;
            _effort = row.Effort;
            if (!_restoring)
            {
                _settings.SelectedPort = _effort.Id;
                PortStore.SaveSettings(_settings);
            }

            _recipeError = null;
            _state = PortStore.LoadState(_settings, _effort.Id);

            try
            {
                _recipe = RecipeStore.Load(_effort.Id);
            }
            catch (Exception ex)
            {
                // A broken recipe must not leave the previous port's card on screen.
                _recipe = null;
                _recipeError = "This port's recipe could not be read, so the launcher cannot install it: " + ex.Message;
                DebugLog.Write("app", "recipe " + _effort.Id + " unreadable: " + ex.Message);
            }
            DebugLog.Write("app", "selected " + _effort.Id + " · phase=" + _state.Phase
                                  + " ready=" + _state.IsReady + " canLaunch=" + _state.CanLaunch);
            if (_recipe is not null && string.IsNullOrWhiteSpace(_recipe.Repo)) _recipe.Repo = _effort.Repo;

            // A link the user chose replaces the shipped one, for the clone, the card and its page.
            if (_settings.RepoOverrides.TryGetValue(_effort.Id, out var overrideLink)
                && !string.IsNullOrWhiteSpace(overrideLink))
            {
                if (_recipe is not null)
                {
                    _recipe.Repo = overrideLink;
                    if (string.IsNullOrWhiteSpace(_recipe.Homepage)) _recipe.Homepage = _recipe.WebUrl;
                }
                _effort.Repo = overrideLink;
            }

            if (_recipe is not null)
            {
                RefreshStatePaths(_effort, _recipe, _state);
                LoadFlags();
            }

            BuildDetail();
        }
        catch (Exception ex)
        {
            _recipe = null;
            _recipeError = "Could not open " + row.Name + ": " + ex.Message;
            StatusText.Text = _recipeError;
        }

        BuildDetail();
    }

    /// <summary>
    /// The recipe decides where a port lives. A workspace rename (or a new version) leaves the
    /// stored absolute path stale, which would hide the Launch button even though the port is there.
    /// </summary>
    private void RefreshStatePaths(Effort effort, Recipe recipe, PortState state)
    {
        var exe = InstallEngine.ResolvePath(_settings, effort.Id, recipe.Run.Exe);
        if (string.IsNullOrWhiteSpace(exe) || !File.Exists(exe)) return;

        var work = InstallEngine.ResolvePath(_settings, effort.Id, recipe.Run.WorkingDir) ?? state.WorkDir;
        var changed = !string.Equals(state.Exe, exe, StringComparison.OrdinalIgnoreCase)
                      || !string.Equals(state.WorkDir, work, StringComparison.OrdinalIgnoreCase);

        state.Exe = exe;
        state.WorkDir = work;
        if (changed) PortStore.SaveState(_settings, effort.Id, state);
    }

    private void LoadFlags()
    {
        if (_effort is null || _recipe is null) return;

        _flags.Clear();
        var cached = PortStore.LoadFlagCache(_settings, _effort.Id);
        // Cached/user edits come first so an entry added to flags.json (incl. an existing key) is kept.
        _flags.AddRange(FlagScanner.Merge(cached, _recipe.Flags));

        _options = PortStore.LoadOptions(_settings, _effort.Id);
        foreach (var flag in _flags)
        {
            var on = _options.TryGetValue(flag.Key, out var stored)
                ? stored == "1"
                : string.Equals(flag.Default, "1", StringComparison.Ordinal)
                  || (flag.Kind == FlagKind.Env && !string.IsNullOrWhiteSpace(flag.Default));
            var value = _options.TryGetValue(flag.Key + ":value", out var storedValue)
                ? storedValue
                : !string.IsNullOrWhiteSpace(flag.Value) && string.IsNullOrWhiteSpace(flag.Default)
                    ? flag.Value
                    : flag.Default;

            flag.IsChecked = on;
            flag.Value = flag.Kind == FlagKind.Switch ? null : value;
        }

        // An install from an older build may predate the current scanner: fill the gap once.
        if (_state.IsReady && !PortStore.FlagCacheExists(_settings, _effort.Id)) _ = RescanFlagsAsync();
    }

    // ---------------------------------------------------------------- detail

    private void BuildDetail()
    {
        DetailPanel.Children.Clear();
        _bar = null;
        _phaseText = null;
        _primary = null;
        _cancel = null;
        _uninstall = null;
        _logBox = null;
        _logToggle = null;
        _live = null;
        _copyLog = null;
        _optionsHost = null;
        _versionCombo = null;

        if (_effort is null)
        {
            DetailPanel.Children.Add(Muted(_listNote ?? "Choose a port above."));
            return;
        }

        if (_recipe is null)
        {
            DetailPanel.Children.Add(Muted(_recipeError ?? "No install recipe for this port in this build."));
            return;
        }

        var e = _effort;

        DetailPanel.Children.Add(BuildHeader(e));
        if (e.FromBuildWatch && !e.FromPortwatch && !RunnerCatalog.IsUserEntry(e.Id))
            DetailPanel.Children.Add(BuildBuildWatchNotice());
        if (e.Private) DetailPanel.Children.Add(BuildPrivateNotice(e));
        else if (e.RepoGone) DetailPanel.Children.Add(BuildNukedNotice(e));
        if (string.Equals(e.Platform, "linux", StringComparison.OrdinalIgnoreCase) && OperatingSystem.IsWindows())
            DetailPanel.Children.Add(BuildLinuxOnlyNotice());

        if (!e.Private && !RecipeStore.HasRecipe(e.Id))
            DetailPanel.Children.Add(BuildUnsupportedNotice());

        if (!string.IsNullOrWhiteSpace(_recipe.Notice.Title))
            DetailPanel.Children.Add(BuildRecipeNotice());

        DetailPanel.Children.Add(BuildActions());
        DetailPanel.Children.Add(BuildProgress());
        DetailPanel.Children.Add(BuildStatusBand(e));

        if (_row is { NeedsUpdate: true } && PinnedTag(e.Id).Length == 0) DetailPanel.Children.Add(BuildUpdateBox());

        DetailPanel.Children.Add(BuildBody(e));

        DetailPanel.Children.Add(new Border { Style = (Style)FindResource("Divider") });
        BuildOptionsBlock();

        if (!string.IsNullOrWhiteSpace(_recipe.Notes))
        {
            DetailPanel.Children.Add(new TextBlock
            {
                Text = _recipe.Notes,
                Style = (Style)FindResource("Meta"),
                MaxWidth = 720,
                Margin = new Thickness(0, 10, 0, 0),
                HorizontalAlignment = HorizontalAlignment.Left
            });
        }


        UpdateActions();
        UpdateProgress(null);
        RefreshLogBox();
        DetailScroll.ScrollToTop();
    }

    /// <summary>Set the detail-wide flag before building the card, so first paint reflows correctly.</summary>
    private void UpdateDetailWidth()
    {
        var width = DetailScroll?.ActualWidth ?? 0;
        if (width > 0) _detailNarrow = width < 820;
    }

    private UIElement BuildBody(Effort e)
    {
        UpdateDetailWidth();
        var prosCons = BuildProsCons(e);
        var hasAbout = !string.IsNullOrWhiteSpace(e.Summary);
        var side = (FrameworkElement)BuildSideCard();

        // No summary or lists to fill the left column: do not leave the metadata card stranded
        // across an empty gap. Put it under the heading at a readable width instead.
        if (!hasAbout && prosCons is null)
        {
            var solo = new StackPanel
            {
                MaxWidth = 1080,
                HorizontalAlignment = _detailNarrow ? HorizontalAlignment.Stretch : HorizontalAlignment.Left,
                Margin = new Thickness(0, 2, 0, 0)
            };
            solo.Children.Add(new TextBlock { Text = "ABOUT THIS BUILD", Style = (Style)FindResource("H2") });
            side.Margin = new Thickness(0, 8, 0, 0);
            if (_detailNarrow)
            {
                side.HorizontalAlignment = HorizontalAlignment.Stretch;
            }
            else
            {
                side.Width = 520;
                side.HorizontalAlignment = HorizontalAlignment.Left;
            }
            solo.Children.Add(side);
            return solo;
        }

        var left = new StackPanel();
        left.Children.Add(BuildAbout(e, hasAbout));
        if (prosCons is not null) left.Children.Add(prosCons);

        if (_detailNarrow)
        {
            var single = new StackPanel
            {
                MaxWidth = 1080,
                HorizontalAlignment = HorizontalAlignment.Stretch,
                Margin = new Thickness(0, 2, 0, 0)
            };
            single.Children.Add(left);
            side.Margin = new Thickness(0, 16, 0, 0);
            single.Children.Add(side);
            return single;
        }

        var grid = new Grid
        {
            MaxWidth = 1080,
            HorizontalAlignment = HorizontalAlignment.Left,
            Margin = new Thickness(0, 2, 0, 0)
        };
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(32) });
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(300) });
        grid.Children.Add(left);
        Grid.SetColumn(side, 2);
        grid.Children.Add(side);
        return grid;
    }

    /// <summary>1..3 for the furthest-along supported ports on this PC that have a repository, else 0.</summary>
    private int ProgressPlace(Effort e)
    {
        var windows = OperatingSystem.IsWindows();
        if (string.IsNullOrWhiteSpace(e.Repo) || e.Percent <= 0
            || (e.FromBuildWatch && !e.FromPortwatch) || !Score.SupportedHere(e, _rig, windows)) return 0;
        var ranked = _rows
            .Where(r => !string.IsNullOrWhiteSpace(r.Effort.Repo) && r.Effort.Percent > 0
                        && !(r.Effort.FromBuildWatch && !r.Effort.FromPortwatch)
                        && Score.SupportedHere(r.Effort, _rig, windows))
            .OrderByDescending(r => r.Effort.Percent)
            .Take(3)
            .ToList();
        for (var i = 0; i < ranked.Count; i++)
            if (string.Equals(ranked[i].Effort.Id, e.Id, StringComparison.OrdinalIgnoreCase)) return i + 1;
        return 0;
    }

    private static LinearGradientBrush PlaceBrush(int place)
    {
        var stops = place switch
        {
            1 => new[] { "#6B4708", "#A06A14", "#8A5A12", "#A06A14", "#6B4708" },        // gold, readable on both themes
            2 => new[] { "#4F5358", "#70757D", "#5F6368", "#70757D", "#4F5358" },        // silver
            _ => new[] { "#5A2E12", "#8B4513", "#6B3A1A", "#8B4513", "#5A2E12" }         // bronze
        };
        var brush = new LinearGradientBrush { StartPoint = new Point(0, 0), EndPoint = new Point(1, 0) };
        for (var i = 0; i < stops.Length; i++)
            brush.GradientStops.Add(new GradientStop((Color)ColorConverter.ConvertFromString(stops[i]), i / 4.0));
        return brush;
    }

    private UIElement BuildHeader(Effort e)
    {
        var stack = new StackPanel { Margin = new Thickness(0, 0, 0, 10) };

        var row = new Grid();
        row.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        row.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });

        var titleLine = new StackPanel { Orientation = Orientation.Horizontal };
        titleLine.Children.Add(new TextBlock { Text = e.Name, Style = (Style)FindResource("H1"), FontSize = 24 });

        var place = ProgressPlace(e);
        if (place > 0)
        {
            titleLine.Children.Add(new TextBlock
            {
                Text = "#" + place,
                Style = (Style)FindResource("H1"),
                FontSize = 24,
                Foreground = PlaceBrush(place),
                Margin = new Thickness(10, 0, 0, 0),
                VerticalAlignment = VerticalAlignment.Center,
                ToolTip = place == 1
                    ? "The furthest-along port that runs on this PC, with a repository"
                    : $"Number {place} of the furthest-along ports that run on this PC, with a repository"
            });
        }

        row.Children.Add(titleLine);

        var rank = new TextBlock
        {
            Text = _row?.Rank ?? e.Rank.ToString("00"),
            Style = (Style)FindResource("Mono"),
            Foreground = Brush("MutedBrush"),
            VerticalAlignment = VerticalAlignment.Bottom,
            Margin = new Thickness(0, 0, 0, 4)
        };
        Grid.SetColumn(rank, 1);
        row.Children.Add(rank);
        stack.Children.Add(row);

        var meta = new List<string>
        {
            e.Gpu.Length > 0 ? string.Join("/", e.Gpu) : "any GPU"
        };
        if (!string.IsNullOrWhiteSpace(e.Approach)) meta.Add(e.Approach);
        if (e.Stars > 0) meta.Add($"{e.Stars} ★");
        meta.Add(e.Repo);

        stack.Children.Add(new TextBlock
        {
            Text = string.Join("   ·   ", meta),
            Style = (Style)FindResource("Meta"),
            Margin = new Thickness(0, 7, 0, 0),
            TextTrimming = TextTrimming.CharacterEllipsis,
            MaxWidth = 900,
            HorizontalAlignment = HorizontalAlignment.Left
        });

        // Who is in this port right now, from the public board. Read in the background so the
        // card never waits on the network.
        _live = new TextBlock
        {
            Text = "reading the board…",
            Style = (Style)FindResource("Meta"),
            Margin = new Thickness(0, 4, 0, 0),
            HorizontalAlignment = HorizontalAlignment.Left
        };
        stack.Children.Add(_live);
        _ = LoadLiveAsync(e.Id);

        return stack;
    }

    /// <summary>Fills the card's live line once the board answers, or says it could not reach it.</summary>
    private async Task LoadLiveAsync(string portId)
    {
        var counts = await BoardClient.CountsAsync(_settings, portId);
        if (!IsLoaded) return;

        Dispatcher.Invoke(() =>
        {
            if (_live is null || _effort?.Id != portId) return;

            if (counts is null)
            {
                _live.Text = "the board could not be reached";
                return;
            }

            var parts = new List<string>
            {
                counts.Playing switch
                {
                    0 => "nobody in this port right now",
                    1 => "1 person in this port",
                    _ => $"{counts.Playing} people in this port"
                }
            };
            if (counts.Reviews > 0 && counts.Verdict is { } verdict)
                parts.Add($"{counts.Reviews} review{(counts.Reviews == 1 ? "" : "s")} · {verdict:0.0}/5");
            else
                parts.Add("no reviews yet");
            _live.Text = string.Join("   ·   ", parts);
        });
    }

    private UIElement BuildLinuxOnlyNotice()
    {
        return new Border
        {
            BorderBrush = Brush("LineBrush"),
            BorderThickness = new Thickness(1),
            CornerRadius = new CornerRadius(5),
            Padding = new Thickness(10, 8, 10, 8),
            Margin = new Thickness(0, 0, 0, 12),
            Child = new TextBlock
            {
                Text = "NATIVE LINUX — this build runs on Linux only. It is listed here so you can see " +
                       "it, but it cannot be installed or launched from Windows.",
                TextWrapping = TextWrapping.Wrap,
                FontSize = 12
            }
        };
    }

    /// <summary>A build its author has not published: say so, instead of failing an install.</summary>
    private UIElement BuildPrivateNotice(Effort e) =>
        BuildNotice("This build is private",
            $"{e.Name} is not published. The author's repository is not public, or GitHub has "
            + "blocked it, so there is nothing to download. ViceLauncher cannot install or launch "
            + "it. Nothing on your PC is changed, and an existing copy from elsewhere is untouched.");

    private UIElement BuildNukedNotice(Effort effort)
    {
        var installed = PortStore.PortExists(_settings, effort.Id);
        var text = installed
            ? "☣ NUKED — the repository is gone. Your install is untouched and still launches. " +
              "You can change the repository link in Tools, or wait for an update."
            : "☣ NUKED — the repository is gone, so this build cannot be downloaded. " +
              "You can change the repository link in Tools, or wait for an update.";
        return new Border
        {
            BorderBrush = Brush("DangerBrush"),
            BorderThickness = new Thickness(1),
            CornerRadius = new CornerRadius(5),
            Padding = new Thickness(10, 8, 10, 8),
            Margin = new Thickness(0, 0, 0, 12),
            Child = new TextBlock
            {
                Text = text,
                TextWrapping = TextWrapping.Wrap,
                Foreground = Brush("DangerBrush"),
                FontSize = 12
            }
        };
    }

    private UIElement BuildActions()
    {
        // Two tidy rows: what starts the port, then the things you do around it. Wrapping keeps
        // every button usable on a narrow window instead of clipping the last one.
        var primaryRow = new WrapPanel
        {
            Orientation = Orientation.Horizontal,
            Margin = new Thickness(0, 0, 0, 8)
        };
        var secondaryRow = new WrapPanel { Orientation = Orientation.Horizontal };

        _primary = new Button
        {
            Style = (Style)FindResource("Primary"),
            MinWidth = 138,
            Padding = new Thickness(24, 10, 24, 10),
            FontSize = 13.5
        };
        _primary.Click += Primary_Click;
        primaryRow.Children.Add(_primary);

        var portMods = new Button
        {
            Style = (Style)FindResource("Secondary"),
            Content = "Mods",
            Margin = new Thickness(8, 0, 0, 0),
            ToolTip = "The mods that work on this port, and what is installed"
        };
        portMods.Click += (_, _) => ShowModsForPort(_effort);
        _modsBtn = portMods;
        primaryRow.Children.Add(portMods);

        primaryRow.Children.Add(BuildNoModsButton());

        _cancel = new Button
        {
            Style = (Style)FindResource("Secondary"),
            Content = "Cancel",
            Margin = new Thickness(8, 0, 0, 0),
            Visibility = Visibility.Collapsed
        };
        _cancel.Click += (_, _) => _installCts?.Cancel();
        primaryRow.Children.Add(_cancel);

        // Next to Launch: the port's named saves, including the pre-made ones it ships with.
        var saveManager = new Button
        {
            Style = (Style)FindResource("Secondary"),
            Content = "Save manager",
            Margin = new Thickness(8, 0, 0, 0),
            IsEnabled = _recipe is not null,
            ToolTip = "Keep, import, restore and share this port's saves"
        };
        saveManager.Click += (_, _) =>
        {
            if (_effort is null || _recipe is null) return;
            new SaveManagerWindow(_settings, _effort, _recipe).ShowDialog();
        };
        primaryRow.Children.Add(saveManager);

        // Pin this port to the Play screen; one port at a time.
        var pin = new Button
        {
            Style = (Style)FindResource("Ghost"),
            Content = string.Equals(_settings.FavoritePort, _effort?.Id, StringComparison.OrdinalIgnoreCase)
                ? "\u2605 Pinned" : "\u2606 Pin to Play",
            Margin = new Thickness(8, 0, 0, 0)
        };
        pin.Click += (_, _) => { if (_effort is not null) ToggleFavorite(_effort.Id); };
        primaryRow.Children.Add(pin);

        var tools = new Button
        {
            Style = (Style)FindResource("Ghost"),
            Content = "Tools",
            Margin = new Thickness(16, 0, 0, 0)
        };
        tools.Click += (_, _) => OpenPortTools();
        primaryRow.Children.Add(tools);

        // The utility row: everything that opens, links or removes, kept apart from Launch.
        var open = new Button
        {
            Style = (Style)FindResource("Ghost"),
            Content = "Open folder"
        };
        open.Click += (_, _) => OpenPath(PathService.PortDir(_settings, _effort!.Id));
        secondaryRow.Children.Add(open);

        var shortcut = new Button
        {
            Style = (Style)FindResource("Ghost"),
            Content = "Desktop shortcut",
            Margin = new Thickness(8, 0, 0, 0),
            ToolTip = "Put a shortcut on the Desktop that starts this port"
        };
        shortcut.Click += (_, _) =>
        {
            if (_effort is null) return;
            var result = DesktopShortcuts.Create(_settings, _effort.Id);
            StatusText.Text = result.Message;
        };
        secondaryRow.Children.Add(shortcut);

        var repoUrl = _recipe?.WebUrl;
        if (string.IsNullOrWhiteSpace(repoUrl) && !string.IsNullOrWhiteSpace(_effort?.Repo))
            repoUrl = RepoWeb(_effort.Repo);
        if (!string.IsNullOrWhiteSpace(repoUrl))
        {
            var repo = new Button
            {
                Style = (Style)FindResource("Secondary"),
                Margin = new Thickness(8, 0, 0, 0),
                Padding = new Thickness(12, 6, 12, 6),
                ToolTip = "Open this port's repository on GitHub"
            };
            var content = new StackPanel { Orientation = Orientation.Horizontal };
            content.Children.Add(new System.Windows.Shapes.Path
            {
                Data = (Geometry)FindResource("GitHubMark"),
                Fill = Brush("AccentBrush"),
                Width = 14,
                Height = 14,
                Stretch = Stretch.Uniform,
                VerticalAlignment = VerticalAlignment.Center
            });
            content.Children.Add(new TextBlock
            {
                Text = "GitHub",
                FontSize = 12,
                FontWeight = FontWeights.SemiBold,
                Margin = new Thickness(7, 0, 0, 0),
                VerticalAlignment = VerticalAlignment.Center
            });
            repo.Content = content;
            repo.Click += (_, _) => OpenPath(repoUrl);
            secondaryRow.Children.Add(repo);
        }

        // Only when sharing is on: a review is a public post, and it is one per port per day.
        if (_settings.ShareData == true && PortStore.PortExists(_settings, _effort!.Id))
        {
            var rate = new Button
            {
                Style = (Style)FindResource("Ghost"),
                Content = "Review",
                ToolTip = "Post a public review of this port: a verdict, and the machine it ran on.",
                Margin = new Thickness(8, 0, 0, 0)
            };
            rate.Click += (_, _) => OpenReview();
            secondaryRow.Children.Add(rate);
        }

        if (RunnerCatalog.IsUserEntry(_effort!.Id))
        {
            var edit = new Button
            {
                Style = (Style)FindResource("Ghost"),
                Content = "Edit runner",
                Margin = new Thickness(8, 0, 0, 0)
            };
            edit.Click += (_, _) =>
            {
                var entry = RunnerCatalog.Find(_effort!.Id);
                if (entry is null) return;

                new RunnerWindow(() => { }, entry, _rows.Select(r => r.Effort.Id).ToList(), _settings)
                {
                    Owner = this
                }.ShowDialog();

                _ = LoadPortsAsync(false, notify: false);
            };
            secondaryRow.Children.Add(edit);
        }

        _uninstall = new Button
        {
            Style = (Style)FindResource("Danger"),
            Content = "Uninstall",
            Margin = new Thickness(8, 0, 0, 0),
            Visibility = PortStore.PortExists(_settings, _effort!.Id) ? Visibility.Visible : Visibility.Collapsed
        };
        _uninstall.Click += Uninstall_Click;
        secondaryRow.Children.Add(_uninstall);

        var outer = new StackPanel();
        outer.Children.Add(primaryRow);
        outer.Children.Add(new Border
        {
            Height = 1,
            Background = Brush("LineBrush"),
            Opacity = 0.6,
            Margin = new Thickness(0, 0, 0, 10)
        });
        outer.Children.Add(secondaryRow);

        // Playtime for this port, right under its buttons: what it has cost so far.
        var played = PortStore.LoadState(_settings, _effort!.Id);
        if (played.PlaytimeSeconds >= 60)
        {
            outer.Children.Add(new TextBlock
            {
                Text = $"{played.PlaytimeText} played  \u00b7  {Count(played.Runs, "run")}",
                Style = (Style)FindResource("Meta"),
                FontSize = 11.5,
                Margin = new Thickness(0, 10, 0, 12)
            });
        }
        var shaderNote = ShaderNote();
        if (!string.IsNullOrWhiteSpace(shaderNote.Text)) outer.Children.Add(shaderNote);
        return outer;
    }

    /// <summary>One line on the card saying whether this build's shaders are warm, and when.</summary>
    private System.Windows.Controls.TextBlock ShaderNote()
    {
        var note = new System.Windows.Controls.TextBlock
        {
            Style = (Style)FindResource("Meta"),
            FontSize = 11.5,
            Margin = new Thickness(0, 8, 0, 0)
        };

        if (!ShaderStatus.Prepared(_state))
        {
            note.Text = "Shaders are not prepared for this build. The first launch compiles them as it plays; "
                        + "Prepare shaders does it in one go.";
            return note;
        }

        var at = _state.ShadersPreparedAt!.Value;
        if (ShaderStatus.Stale(_state))
        {
            note.Foreground = Brush("WarnBrush");
            note.Text = $"Shaders were prepared {Ago(at)} for "
                        + $"{Shorten(_state.ShadersPreparedFor ?? "another build", 20)}, but "
                        + $"{Shorten(_state.InstalledRef ?? "another build", 20)} is installed now, so they are out "
                        + "of date: prepare them again.";
            return note;
        }

        note.Foreground = Brush("SuccessBrush");
        note.Text = "Shaders prepared " + Ago(at) + " for "
                    + Shorten(_state.InstalledRef ?? "this build", 20) + ".";
        return note;
    }

    /// <summary>A simple queue: install every port in the list that is not installed, one at a time.</summary>
    private async void InstallAll_Click(object sender, RoutedEventArgs e)
    {
        if (_busy || _running) return;

        var missing = _rows
            .Where(r => !PortStore.PortExists(_settings, r.Effort.Id))
            .Where(r => !r.Effort.RepoGone)
            .Where(r => !string.IsNullOrWhiteSpace(r.Effort.Repo))
            .Where(r => RecipeStore.HasRecipe(r.Effort.Id))
            .ToList();
        var skipped = _rows.Count(r => !PortStore.PortExists(_settings, r.Effort.Id)) - missing.Count;
        if (missing.Count == 0)
        {
            StatusText.Text = "Every port that can be installed is already installed.";
            return;
        }

        var skipNote = skipped > 0
            ? $"\n\n{Count(skipped, "port")} are skipped: no repository or no install recipe."
            : "";
        var answer = Dialog.Confirm(this, "Install all ports?",
            $"Install {Count(missing.Count, "port")} one after another?\n\nEach one downloads or builds in turn; use the install queue window to skip the current port or stop the queue.{skipNote}",
            "Start installing");
        if (!answer) return;

        await RunPortQueueAsync("Install", "Installing", missing);
    }

    /// <summary>Update every installed port that the update check says is behind.</summary>
    private async void UpdateAll_Click(object sender, RoutedEventArgs e)
    {
        if (_busy || _running)
        {
            StatusText.Text = _running
                ? "Stop the port first, then update."
                : "An install is already running; wait for it to finish.";
            return;
        }
        if (_portsChecking)
        {
            StatusText.Text = "An update check is already running.";
            return;
        }

        // A fresh check when nothing is known yet, or some installed ports could not be checked.
        if (_portsChecked == 0 || _portsUnknown > 0)
        {
            _suppressAutoUpdate = true;
            try { await CheckPortUpdatesAsync(); }
            finally { _suppressAutoUpdate = false; }
        }
        if (_busy || _running) return;

        var outdated = _rows
            .Where(r => r.NeedsUpdate && PortStore.PortExists(_settings, r.Effort.Id))
            .ToList();
        if (outdated.Count == 0)
        {
            StatusText.Text = "Every installed port is up to date.";
            return;
        }

        var names = string.Join(", ", outdated.Take(5).Select(r => r.Name));
        if (outdated.Count > 5) names += ", …";
        var answer = Dialog.Confirm(this, $"Update {Count(outdated.Count, "port")}?",
            $"Update {names} one after another?\n\nEach update downloads or builds in turn; use the install queue window to skip the current port or stop the queue.",
            "Start updating");
        if (!answer) return;

        await RunPortQueueAsync("Update", "Updating", outdated);
    }

    private async Task RunPortQueueAsync(string verb, string gerund, List<PortRow> targets)
    {
        var queue = new ObservableCollection<PortRow>(targets);
        var gate = new InstallQueueWindow(queue, verb) { Owner = this };
        gate.SkipRequested += () => _installCts?.Cancel();
        gate.Show();
        _queueRunning = true;

        try
        {
            while (queue.Count > 0 && !gate.Stopped)
            {
                await gate.WaitWhilePausedAsync();
                if (gate.Stopped) break;

                var row = queue[0];
                gate.SetCurrent(row);
                PortList.SelectedItem = row;
                await Task.Delay(200);
                await InstallAsync();

                queue.Remove(row);
            }
        }
        finally
        {
            _queueRunning = false;
            gate.Close();
        }

        StatusText.Text = verb == "Update" ? "Update queue finished." : "Install queue finished.";
    }

    /// <summary>Runs the port's documented shader warm-up from the card, without opening Tools.</summary>
    /// <summary>A warm-up runs for minutes with little output, so show it moving and how long it has taken.</summary>
    private void ShaderPrepStart()
    {
        _shaderPrepRunning = true;
        _shaderStart = DateTime.UtcNow;
        _shaderLine = null;
        _shaderActivity = ActivityCenter.Shared.Start("Preparing shaders for " + (_effort?.Name ?? "this port"),
            "Warming shaders · 0:00");

        if (_bar is not null)
        {
            _bar.Value = 0;
            _bar.IsIndeterminate = true;
            _bar.Visibility = Visibility.Visible;
        }

        if (_phaseText is not null)
        {
            _phaseText.Foreground = Brush("MutedBrush");
            _phaseText.Text = "Warming shaders · 0:00";
            _phaseText.Visibility = Visibility.Visible;
        }

        _shaderTimer?.Stop();
        _shaderTimer = new DispatcherTimer { Interval = TimeSpan.FromSeconds(1) };
        _shaderTimer.Tick += (_, _) => ShaderTick();
        _shaderTimer.Start();
    }

    private void ShaderTick()
    {
        if (!_shaderPrepRunning || _phaseText is null) return;

        var span = DateTime.UtcNow - _shaderStart;
        var text = $"Warming shaders · {(int)span.TotalMinutes}:{span.Seconds:00}";

        if (!string.IsNullOrWhiteSpace(_shaderLine))
        {
            var line = _shaderLine!.Trim();
            if (line.Length > 90) line = line[..90];
            text += " · " + line;
        }

        _phaseText.Text = text;
        ActivityCenter.Shared.Update(_shaderActivity, null, text);
    }

    private void ShaderPrepStop()
    {
        _shaderPrepRunning = false;
        _shaderTimer?.Stop();
        _shaderTimer = null;
        UpdateProgress(null);
    }

    private async Task SyncSharedSavesAsync(Effort effort, Recipe recipe, Action<string> marshal, bool push)
    {
        var act = ActivityCenter.Shared.Start(
            (push ? "Saving" : "Loading") + " shared saves for " + effort.Name,
            push ? "Copying shared saves out…" : "Copying shared saves in…");
        try
        {
            await Task.Run(() =>
            {
                void Log(string line)
                {
                    ActivityCenter.Shared.Update(act, null, line);
                    marshal(line);
                }
                if (push) PortTools.PushSharedSaves(_settings, effort.Id, recipe, Log);
                else PortTools.PullSharedSaves(_settings, effort.Id, recipe, Log);
            });
            ActivityCenter.Shared.Complete(act, push ? "Shared saves saved" : "Shared saves loaded");
        }
        catch (Exception ex)
        {
            ActivityCenter.Shared.Fail(act, ex.Message);
            throw;
        }
    }

    private async Task PrepareShadersAsync(Button button)
    {
        // The same button stops a warm-up that is already running.
        if (_shaderCts is not null)
        {
            _shaderCts.Cancel();
            return;
        }

        var effort = _effort;
        var recipe = _recipe;
        if (effort is null || recipe is null || _busy || _running) return;

        _shaderCts = new CancellationTokenSource();
        button.Content = "Stop shaders";
        StatusText.Text = "Preparing shaders...";
        ShaderPrepStart();

        try
        {
            var marshal = new Action<string>(line =>
            {
                _shaderLine = line;
                Dispatcher.BeginInvoke(new Action(() => AppendLog(line)));
            });

            var code = await PortTools.PrepareShadersAsync(_settings, effort.Id, recipe, marshal,
                _shaderCts.Token);

            AppendLog("Shader warm-up exited with " + code + ".");
            StatusText.Text = code == 0 ? "Shader warm-up finished." : "Shader warm-up exited with " + code + ".";
            if (code == 0) ActivityCenter.Shared.Complete(_shaderActivity, "Shader warm-up finished");
            else ActivityCenter.Shared.Fail(_shaderActivity, "Exited with code " + code);

            // The card says when this build's shaders were made, so redraw it with the answer.
            if (code == 0 && ReferenceEquals(_effort, effort))
            {
                _state = PortStore.LoadState(_settings, effort.Id);
                BuildDetail();
            }
        }
        catch (OperationCanceledException)
        {
            ActivityCenter.Shared.Cancel(_shaderActivity, "Shader warm-up stopped");
            StatusText.Text = "Shader warm-up stopped.";
            AppendLog("Shader warm-up stopped.");
        }
        catch (Exception ex)
        {
            ActivityCenter.Shared.Fail(_shaderActivity, ex.Message);
            StatusText.Text = "Shader warm-up failed: " + ex.Message;
            AppendLog("Shader warm-up failed: " + ex.Message);
        }
        finally
        {
            _shaderActivity = null;
            _shaderCts?.Dispose();
            _shaderCts = null;
            button.Content = "Prepare shaders";
            ShaderPrepStop();
        }
    }

    private void AddRunner_Click(object sender, RoutedEventArgs e)    {
        new RunnerWindow(() => { }, null, _rows.Select(r => r.Effort.Id).ToList(), _settings)
        {
            Owner = this
        }.ShowDialog();
        _ = LoadPortsAsync(false, notify: false);
    }

    private void OpenPortTools()
    {
        if (_effort is null || _recipe is null) return;

        try
        {
            new PortToolsWindow(_settings, _effort, _recipe, _scan, _state,
                line => Dispatcher.BeginInvoke(new Action(() => AppendLog(line))),
                _busy || _running)
            {
                Owner = this
            }.ShowDialog();
        }
        catch (Exception ex)
        {
            // A window that fails to build must not look like a crash of the whole launcher.
            DebugLog.Write("error", "tools window: " + ex);
            StatusText.Text = "Could not open Tools: " + ex.Message;
            AppendLog("Could not open Tools: " + ex.Message);
        }

        BuildDetail();
    }

    private UIElement BuildStatusBand(Effort e)
    {
        var hasBuild = e.Fps > 0;
        var isBuildWatch = e.FromBuildWatch && !e.FromPortwatch;
        var columns = isBuildWatch ? 4 : 5;

        var grid = new Grid { MaxWidth = 1200, HorizontalAlignment = HorizontalAlignment.Left };
        for (var i = 0; i < columns; i++)
            grid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });

        var col = 0;
        var fit = BandCell("FIT FOR THIS PC", hasBuild ? e.Fit.ToString() : "–",
            hasBuild ? Score.FitLabel(e.Fit) : "no playable build", hasBuild, true);
        Grid.SetColumn(fit, col++);
        grid.Children.Add(fit);

        if (!isBuildWatch)
        {
            var bar = new ProgressBar
            {
                Style = (Style)FindResource("Bar"),
                Height = 4,
                Minimum = 0,
                Maximum = 100,
                Value = e.Percent,
                Margin = new Thickness(0, 6, 0, 4),
                Width = 120,
                HorizontalAlignment = HorizontalAlignment.Left
            };
            // Fills up from zero on its first appearance; later values are set as usual.
            BarFill.Reveal(bar);
            var progress = BandCell("PROGRESS", e.Percent > 0 ? $"{e.Percent:0.#}%" : "—", "to a finished port", true, false, bar);
            Grid.SetColumn(progress, col++);
            grid.Children.Add(progress);
        }

        var speed = BandCell("SPEED", hasBuild ? $"{e.Fps:0} fps" : "–",
            hasBuild ? "on the test rig" : "no playable build", hasBuild, false);
        Grid.SetColumn(speed, col++);
        grid.Children.Add(speed);

        var graphics = BandCell("GRAPHICS", hasBuild && e.Render > 0 ? $"{e.Render * 100:0}%" : "–",
            hasBuild ? Score.RenderLabel(e.Render) : "no playable build", hasBuild, false);
        Grid.SetColumn(graphics, col++);
        grid.Children.Add(graphics);

        var hasMemory = e.VramGb > 0 || e.RamGb > 0;
        string memoryValue, memorySub;
        if (e.VramGb > 0)
        {
            memoryValue = $"{e.VramGb:0.#} GB";
            memorySub = e.RamGb > 0 ? $"VRAM · {e.RamGb:0.#} GB RAM" : "VRAM used on the test rig";
        }
        else if (e.RamGb > 0)
        {
            memoryValue = $"{e.RamGb:0.#} GB";
            memorySub = "RAM used on the test rig";
        }
        else
        {
            memoryValue = "–";
            memorySub = "not measured";
        }
        var memory = BandCell("MEMORY USE", memoryValue, memorySub, hasMemory, false);
        Grid.SetColumn(memory, col);
        grid.Children.Add(memory);

        var stack = new StackPanel();
        stack.Children.Add(grid);
        stack.Children.Add(new TextBlock
        {
            Text = Score.FitReason(e, _rig, e.Fit),
            Style = (Style)FindResource("Meta"),
            FontSize = 11.5,
            Margin = new Thickness(0, 10, 0, 0),
            MaxWidth = 720,
            HorizontalAlignment = HorizontalAlignment.Left
        });

        return new Border
        {
            BorderBrush = Brush("LineBrush"),
            BorderThickness = new Thickness(0, 1, 0, 1),
            Padding = new Thickness(0, 14, 0, 14),
            Margin = new Thickness(0, 0, 0, 16),
            Child = stack
        };
    }

    private Border BandCell(string label, string value, string sub, bool strong, bool first, UIElement? extra = null)
    {
        var stack = new StackPanel();
        stack.Children.Add(FieldLabel(label));
        stack.Children.Add(new TextBlock
        {
            Text = value,
            FontSize = 26,
            FontWeight = FontWeights.SemiBold,
            Foreground = strong ? Brush("TextBrush") : Brush("MutedBrush"),
            LineHeight = 30
        });

        if (extra is not null) stack.Children.Add(extra);

        stack.Children.Add(new TextBlock
        {
            Text = sub,
            Style = (Style)FindResource("Meta"),
            FontSize = 11,
            Margin = new Thickness(0, 2, 0, 0)
        });

        return new Border
        {
            BorderBrush = Brush("LineBrush"),
            BorderThickness = new Thickness(first ? 0 : 1, 0, 0, 0),
            Padding = new Thickness(first ? 0 : 18, 0, 18, 0),
            Child = stack
        };
    }

    private UIElement BuildUpdateBox()
    {
        var box = new Border
        {
            Background = Brush("PanelBrush"),
            BorderBrush = Brush("WarnBrush"),
            BorderThickness = new Thickness(1),
            CornerRadius = new CornerRadius(4),
            Padding = new Thickness(14, 12, 14, 12),
            Margin = new Thickness(0, 0, 0, 16),
            MaxWidth = 900,
            HorizontalAlignment = HorizontalAlignment.Left
        };

        var stack = new StackPanel();
        stack.Children.Add(new TextBlock
        {
            Text = "An update is available",
            FontSize = 13,
            FontWeight = FontWeights.SemiBold
        });
        stack.Children.Add(new TextBlock
        {
            Text = string.Equals(_recipe?.Source.Type, "url", StringComparison.OrdinalIgnoreCase)
                ? "this build is a download the launcher keeps; the recipe now names a different file"
                : "installed "
                  + (string.IsNullOrWhiteSpace(_state.InstalledRef) ? "an older release" : UpdateChecker.Short(_state.InstalledRef))
                  + " · latest " + UpdateChecker.Short(_row?.LatestRef),
            Style = (Style)FindResource("Meta"),
            FontSize = 11.5,
            Margin = new Thickness(0, 3, 0, 10)
        });

        var buttons = new StackPanel { Orientation = Orientation.Horizontal };
        var open = new Button
        {
            Style = (Style)FindResource("Secondary"),
            Content = "Open release",
            Margin = new Thickness(0, 0, 8, 0)
        };
        open.Click += (_, _) => OpenPath(_row?.UpdateUrl ?? RepoWeb(_effort?.Repo ?? ""));
        buttons.Children.Add(open);

        var go = new Button
        {
            Style = (Style)FindResource("Primary"),
            Content = "Update now",
            Padding = new Thickness(18, 7, 18, 7)
        };
        go.Click += UpdateNow_Click;
        buttons.Children.Add(go);

        stack.Children.Add(buttons);
        box.Child = stack;
        return box;
    }

    private UIElement BuildBuildWatchNotice() =>
        BuildNotice("From Build Watch - may be outdated",
            "Build Watch has shut down, so this port's information may be outdated. It is shown because it was on the old Build Watch list. Ports on PortWatch take priority.");

    private UIElement BuildUnsupportedNotice() =>
        BuildNotice("This port has not been officially supported by this Launcher",
            "Expect issues and wait for an update.", kind: "unsupported");

    private UIElement BuildRecipeNotice()
    {
        var notice = _recipe!.Notice;
        return BuildNotice(notice.Title, notice.Text, notice.Url, notice.Link, kind: "recipe");
    }

    private void DismissNotice(string portId, string kind, string title, string detail)
    {
        PortStore.DismissNotice(_settings, portId, kind, title, detail);
        PortStore.SaveSettings(_settings);
        if (string.Equals(_effort?.Id, portId, StringComparison.OrdinalIgnoreCase)) BuildDetail();
    }

    private UIElement BuildNotice(string title, string detail, string? url = null, string? linkText = null,
        string kind = "")
    {
        var portId = _effort?.Id;
        if (kind.Length > 0 && portId is not null
            && PortStore.NoticeDismissed(_settings, portId, kind, title, detail))
            return new Border { Visibility = Visibility.Collapsed };
        var icon = new Grid
        {
            Width = 18,
            Height = 17,
            Margin = new Thickness(0, 1, 12, 0),
            VerticalAlignment = VerticalAlignment.Top
        };
        icon.Children.Add(new System.Windows.Shapes.Path
        {
            Data = Geometry.Parse("M9,0 L18,17 L0,17 Z"),
            Fill = Brush("WarnBrush"),
            Stretch = Stretch.Fill
        });
        icon.Children.Add(new TextBlock
        {
            Text = "!",
            FontSize = 11.5,
            FontWeight = FontWeights.Bold,
            Foreground = Brush("WindowBrush"),
            HorizontalAlignment = HorizontalAlignment.Center,
            VerticalAlignment = VerticalAlignment.Bottom,
            Margin = new Thickness(0, 0, 0, 2)
        });

        var text = new StackPanel();
        text.Children.Add(new TextBlock
        {
            Text = title,
            FontSize = 12.5,
            FontWeight = FontWeights.SemiBold,
            TextWrapping = TextWrapping.Wrap
        });
        var detailBlock = new TextBlock
        {
            Text = detail,
            Style = (Style)FindResource("Meta"),
            FontSize = 11.5,
            Margin = new Thickness(0, 2, 0, 0)
        };
        if (!string.IsNullOrWhiteSpace(url) && !string.IsNullOrWhiteSpace(linkText))
        {
            var link = new System.Windows.Documents.Hyperlink(new System.Windows.Documents.Run(linkText))
            {
                Foreground = Brush("AccentBrush")
            };
            link.Click += (_, _) => OpenPath(url);
            detailBlock.Inlines.Add(new System.Windows.Documents.Run(" "));
            detailBlock.Inlines.Add(link);
        }
        text.Children.Add(detailBlock);

        var row = new DockPanel();
        DockPanel.SetDock(icon, Dock.Left);
        row.Children.Add(icon);
        if (kind.Length > 0 && portId is not null)
        {
            var dismiss = new Button
            {
                Style = (Style)FindResource("Ghost"),
                Content = "Dismiss",
                FontSize = 11,
                Padding = new Thickness(8, 3, 8, 3),
                Margin = new Thickness(10, -2, -6, 0),
                VerticalAlignment = VerticalAlignment.Top,
                ToolTip = "Hide this warning"
            };
            dismiss.Click += (_, _) => DismissNotice(portId, kind, title, detail);
            DockPanel.SetDock(dismiss, Dock.Right);
            row.Children.Add(dismiss);
        }
        row.Children.Add(text);

        return new Border
        {
            Background = Brush("PanelBrush"),
            BorderBrush = Brush("WarnBrush"),
            BorderThickness = new Thickness(1),
            CornerRadius = new CornerRadius(4),
            Padding = new Thickness(14, 11, 14, 11),
            Margin = new Thickness(0, 0, 0, 14),
            MaxWidth = 720,
            HorizontalAlignment = HorizontalAlignment.Left,
            Child = row
        };
    }

    private UIElement BuildProgress()
    {
        _bar = new ProgressBar
        {
            Style = (Style)FindResource("Bar"),
            Height = 6,
            Visibility = Visibility.Collapsed
        };

        _phaseText = new TextBlock
        {
            Style = (Style)FindResource("Meta"),
            Margin = new Thickness(0, 6, 0, 0),
            TextTrimming = TextTrimming.CharacterEllipsis,
            TextAlignment = TextAlignment.Center,
            HorizontalAlignment = HorizontalAlignment.Stretch
        };

        // One column up to 720 wide, stretching with the detail pane so it never clips.
        var stack = new StackPanel
        {
            MaxWidth = 720,
            HorizontalAlignment = HorizontalAlignment.Stretch,
            Margin = new Thickness(0, 0, 0, 10)
        };
        stack.Children.Add(_bar);
        stack.Children.Add(_phaseText);
        return stack;
    }

    private UIElement BuildSideCard()
    {
        var stack = new StackPanel();

        if (_effort is not null)
        {
            stack.Children.Add(FieldLabel("VERSION"));
            stack.Children.Add(VersionLines(_effort));
            if (_recipe is not null && VersionPickerApplies(_recipe))
            {
                stack.Children.Add(BuildVersionPicker(_effort));
            }
            else
            {
                stack.Children.Add(new TextBlock
                {
                    Text = _recipe is null
                        ? "No install recipe, so there is no release list."
                        : "This port installs a fixed package; there is no release list to choose from.",
                    Style = (Style)FindResource("Meta"),
                    FontSize = 11,
                    TextWrapping = TextWrapping.Wrap,
                    Margin = new Thickness(0, 6, 0, 0)
                });
            }
            stack.Children.Add(SideDivider());
        }

        var folder = _settings.GameFolder;
        stack.Children.Add(FieldLabel("GAME FOLDER"));
        stack.Children.Add(new TextBlock
        {
            Text = string.IsNullOrWhiteSpace(folder) ? "not set — open Settings and pick it" : folder,
            Style = (Style)FindResource("Mono"),
            FontSize = 11,
            Foreground = Brush(string.IsNullOrWhiteSpace(folder) ? "WarnBrush" : "MutedBrush"),
            TextWrapping = TextWrapping.Wrap,
            Margin = new Thickness(0, 0, 0, 2)
        });

        if (_scan is not null && _scan.LooksLikeGame)
        {
            stack.Children.Add(new TextBlock
            {
                Text = $"{_scan.FileCount} files · {_scan.TotalBytes / 1024.0 / 1024 / 1024:0} GB",
                Style = (Style)FindResource("Meta"),
                FontSize = 11
            });
        }

        stack.Children.Add(SideDivider());

        stack.Children.Add(FieldLabel("UPDATES"));
        stack.Children.Add(new TextBlock
        {
            Text = UpdateText(),
            Style = (Style)FindResource("Meta"),
            FontSize = 11.5
        });

        stack.Children.Add(SideDivider());

        stack.Children.Add(FieldLabel("STATE"));
        stack.Children.Add(new TextBlock
        {
            Text = StateText(),
            Style = (Style)FindResource("Meta"),
            FontSize = 11.5
        });

        stack.Children.Add(SideDivider());

        stack.Children.Add(FieldLabel("MALWARE CHECK"));
        _securityText = new TextBlock
        {
            Text = "Not checked yet. Windows Defender scans the port's own programs.",
            Style = (Style)FindResource("Meta"),
            FontSize = 11.5
        };
        stack.Children.Add(_securityText);

        var scanNow = new Button
        {
            Style = (Style)FindResource("Secondary"),
            Content = "Scan now",
            HorizontalAlignment = HorizontalAlignment.Left,
            Padding = new Thickness(12, 5, 12, 5),
            Margin = new Thickness(0, 10, 0, 0)
        };
        scanNow.Click += (_, _) =>
        {
            if (_effort is not null) ScanInstalledFiles(_state, _effort);
        };
        stack.Children.Add(scanNow);

        return new Border
        {
            Background = Brush("PanelBrush"),
            BorderBrush = Brush("LineBrush"),
            BorderThickness = new Thickness(1),
            CornerRadius = new CornerRadius(10),
            Padding = new Thickness(16, 14, 16, 14),
            VerticalAlignment = VerticalAlignment.Top,
            Child = stack
        };
    }

    /// <summary>The version this PC has, the newest one, and the pin if one is chosen.</summary>
    private UIElement VersionLines(Effort e)
    {
        var stack = new StackPanel { Margin = new Thickness(0, 0, 0, 4) };
        var installed = _state.InstalledRef;
        var latest = _row?.LatestRef;
        stack.Children.Add(VersionLine("Installed",
            string.IsNullOrWhiteSpace(installed) ? "not installed" : UpdateChecker.Short(installed)));
        stack.Children.Add(VersionLine("Latest",
            string.IsNullOrWhiteSpace(latest) ? "not checked yet" : UpdateChecker.Short(latest)));
        var pinned = PinnedTag(e.Id);
        if (pinned.Length > 0)
        {
            var variant = PinnedAsset(e.Id);
            stack.Children.Add(VersionLine("Pinned",
                pinned + (variant.Length > 0 ? " · " + VariantLabel(variant) : "")));
        }
        return stack;
    }

    private UIElement VersionLine(string label, string value)
    {
        var line = new DockPanel { Margin = new Thickness(0, 0, 0, 3) };
        var key = new TextBlock
        {
            Text = label,
            Style = (Style)FindResource("Meta"),
            FontSize = 11,
            Margin = new Thickness(0, 0, 8, 0)
        };
        DockPanel.SetDock(key, Dock.Left);
        line.Children.Add(key);
        line.Children.Add(new TextBlock
        {
            Text = value,
            Style = (Style)FindResource("Mono"),
            FontSize = 11,
            TextWrapping = TextWrapping.Wrap
        });
        return line;
    }

    /// <summary>A recipe that installs from a GitHub release can offer its other releases.</summary>
    private static bool VersionPickerApplies(Recipe recipe) =>
        string.Equals(recipe.Source.Type, "release", StringComparison.OrdinalIgnoreCase)
        && !string.IsNullOrWhiteSpace(recipe.Repo);

    private string PinnedTag(string id) =>
        _settings.PortVersions.TryGetValue(id, out var tag) ? (tag ?? "").Trim() : "";

    private string PinnedAsset(string id) =>
        _settings.PortAssets.TryGetValue(id, out var asset) ? (asset ?? "").Trim() : "";

    private void SetPinnedTag(string id, string tag)
    {
        tag = (tag ?? "").Trim();
        if (tag.Length == 0) _settings.PortVersions.Remove(id);
        else _settings.PortVersions[id] = tag;
        PortStore.SaveSettings(_settings);
    }

    private void SetPinnedAsset(string id, string asset)
    {
        asset = (asset ?? "").Trim();
        if (asset.Length == 0) _settings.PortAssets.Remove(id);
        else _settings.PortAssets[id] = asset;
        PortStore.SaveSettings(_settings);
    }

    /// <summary>One entry in the version list: a release and, when it carries several, the build.</summary>
    private sealed record VersionChoice(string Tag, string Asset, string Label)
    {
        public override string ToString() => Label;
    }

    /// <summary>"AMD · Windows" for larpcity-amd-windows-1.4.zip, so a variant is readable.</summary>
    private static string VariantLabel(string asset)
    {
        var name = System.IO.Path.GetFileNameWithoutExtension(asset).ToLowerInvariant();
        var parts = new List<string>();
        if (name.Contains("amd")) parts.Add("AMD");
        if (name.Contains("nvidia")) parts.Add("NVIDIA");
        if (name.Contains("arc")) parts.Add("Intel Arc");
        else if (name.Contains("intel")) parts.Add("Intel");
        if (name.Contains("linux")) parts.Add("Linux");
        else if (name.Contains("windows") || name.Contains("win64") || name.Contains("win32")) parts.Add("Windows");
        if (name.Contains("arm64") || name.Contains("aarch64")) parts.Add("ARM64");
        else if (name.Contains("x64") || name.Contains("x86_64") || name.Contains("amd64")) parts.Add("x64");
        if (name.Contains("full")) parts.Add("Full");
        if (name.Contains("update") && !name.Contains("full")) parts.Add("Update");
        if (parts.Count == 0)
        {
            var plain = System.IO.Path.GetFileNameWithoutExtension(asset);
            return plain.Length > 30 ? plain[..30] + "…" : plain;
        }
        return string.Join(" · ", parts);
    }

    /// <summary>The release this port installs: Latest, then every release, pre-releases included.</summary>
    private UIElement BuildVersionPicker(Effort e)
    {
        var stack = new StackPanel();

        var combo = new ComboBox
        {
            FontSize = 12,
            Padding = new Thickness(8, 3, 8, 3),
            ToolTip = "Which release and build this port installs. Pre-releases and their AMD/NVIDIA, " +
                      "Windows/Linux variants are listed too."
        };
        combo.Items.Add(new VersionChoice("", "", "Latest"));
        combo.SelectedIndex = 0;
        _versionCombo = combo;
        stack.Children.Add(combo);

        var hint = new TextBlock
        {
            Style = (Style)FindResource("Meta"),
            FontSize = 11,
            TextWrapping = TextWrapping.Wrap,
            Margin = new Thickness(0, 6, 0, 0)
        };
        stack.Children.Add(hint);

        void Sync()
        {
            var choice = combo.SelectedItem as VersionChoice;
            var tag = choice?.Tag ?? "";
            var variant = string.IsNullOrWhiteSpace(choice?.Asset) ? "" : " · " + VariantLabel(choice!.Asset);
            var installed = _state.InstalledRef ?? "";
            if (tag.Length == 0)
                hint.Text = "The next install takes the newest stable release and its default build. " +
                            "Changing versions can break saves or settings.";
            else if (string.Equals(tag, installed, StringComparison.OrdinalIgnoreCase))
                hint.Text = $"{tag}{variant} is installed. Pick another release to update to it; " +
                            "changing versions can break saves or settings.";
            else
                hint.Text = $"Pinned to {tag}{variant}. Launch becomes Update: it installs this build. " +
                            "Changing versions can break saves or settings; a backup is taken first.";
            // The Launch button turns into Update for the chosen release.
            UpdateActions();
        }

        combo.SelectionChanged += (_, _) =>
        {
            if (_fillingVersions) return;
            var choice = combo.SelectedItem as VersionChoice;
            SetPinnedTag(e.Id, choice?.Tag ?? "");
            // Latest means the recipe decides the build again; a release keeps the chosen variant.
            SetPinnedAsset(e.Id, (choice?.Tag ?? "").Length > 0 ? (choice?.Asset ?? "") : "");
            Sync();
        };

        var pinned = PinnedTag(e.Id);
        Sync();
        _ = FillVersionChoicesAsync(combo, e.Id, pinned, PinnedAsset(e.Id), Sync);
        return stack;
    }

    private async Task FillVersionChoicesAsync(ComboBox combo, string id, string pinned, string pinnedAsset, Action after)
    {
        var repo = _recipe?.Repo ?? "";
        List<PortRelease> releases;
        try
        {
            releases = await PortReleases.ForRepoAsync(repo);
        }
        catch
        {
            return;
        }

        // The user may have picked another port while GitHub was answering.
        if (!string.Equals(_effort?.Id, id, StringComparison.OrdinalIgnoreCase)) return;
        if (!ReferenceEquals(_versionCombo, combo)) return;

        _fillingVersions = true;
        try
        {
            // Every build a release carries is its own entry: a pre-release can ship AMD and NVIDIA,
            // Windows and Linux zips, and they are different downloads.
            var pattern = _recipe?.Source.Asset ?? "*";
            foreach (var release in releases)
            {
                if (_recipe is not { } currentRecipe || !UpdateChecker.CarriesBuild(release, currentRecipe)) continue;
                var assets = release.Assets
                    .Where(a => Hardlinker.GlobMatch(a, pattern))
                    .ToList();
                var full = assets.Where(a => !a.Contains("dropin", StringComparison.OrdinalIgnoreCase)).ToList();
                if (full.Count > 0) assets = full;
                if (assets.Count == 0)
                    assets = release.Assets.Where(a => a.EndsWith(".zip", StringComparison.OrdinalIgnoreCase)).ToList();
                if (assets.Count == 0) continue;

                foreach (var asset in assets)
                {
                    var label = release.Tag
                                + (assets.Count > 1 ? " · " + VariantLabel(asset) : "")
                                + (release.PreRelease ? " · pre-release" : "")
                                + (release.Published is { } at ? " · " + at.ToLocalTime().ToString("d MMM yyyy") : "");
                    combo.Items.Add(new VersionChoice(release.Tag, asset, label));
                }
            }

            if (pinned.Length > 0)
            {
                var item = combo.Items.OfType<VersionChoice>()
                    .FirstOrDefault(i => string.Equals(i.Tag, pinned, StringComparison.OrdinalIgnoreCase)
                                         && (pinnedAsset.Length == 0
                                             || string.Equals(i.Asset, pinnedAsset, StringComparison.OrdinalIgnoreCase)))
                    ?? combo.Items.OfType<VersionChoice>()
                        .FirstOrDefault(i => string.Equals(i.Tag, pinned, StringComparison.OrdinalIgnoreCase));
                if (item is null)
                {
                    // A release GitHub no longer lists still has to show as the chosen one.
                    item = new VersionChoice(pinned, pinnedAsset,
                        pinned + (pinnedAsset.Length > 0 ? " · " + VariantLabel(pinnedAsset) : "") + " · pinned");
                    combo.Items.Add(item);
                }
                combo.SelectedItem = item;
            }
        }
        finally
        {
            _fillingVersions = false;
        }
        // The choice was set without a SelectionChanged event: refresh the hint and the Update label.
        after();
    }

    private Border SideDivider() => new()
    {
        Height = 1,
        Margin = new Thickness(0, 12, 0, 10),
        Background = Brush("LineBrush")
    };

    private string UpdateText()
    {
        if (_row is null) return "No update information yet.";

        // A pinned port follows the release the user chose, not the newest one.
        var pinned = _effort is null ? "" : PinnedTag(_effort.Id);
        if (pinned.Length > 0) return $"Pinned to {pinned} · Latest follows releases";

        return _row.UpdateStatus switch
        {
            PortRow.UpdateState.Checking => "Checking this port's repository…",
            PortRow.UpdateState.Current => string.IsNullOrWhiteSpace(_row.VersionDetail)
                ? "Up to date · checked just now"
                : $"{_row.VersionDetail} · checked just now",
            PortRow.UpdateState.Available => "A newer build is available above.",
            _ => string.IsNullOrWhiteSpace(_row.VersionDetail)
                ? "Not checked yet."
                : _row.VersionDetail
        };
    }

    private string StateText()
    {
        var line = _state.Phase switch
        {
            "NotInstalled" => "Not installed",
            "Ready" => "Ready to launch",
            "Running" => "Running",
            "Stopped" => "Stopped",
            "Failed" => "Last install failed",
            "Cancelled" => "Install cancelled",
            _ => _state.Phase
        };

        if (_state.InstalledAt is DateTime at)
            line += " · installed " + Ago(at.ToUniversalTime());

        if (!string.IsNullOrWhiteSpace(_state.InstalledRef))
            line += Environment.NewLine + UpdateChecker.Short(_state.InstalledRef);

        return line;
    }

    private UIElement BuildLog()
    {
        _logBox = new TextBox
        {
            IsReadOnly = true,
            AcceptsReturn = true,
            TextWrapping = TextWrapping.NoWrap,
            FontFamily = new FontFamily("Cascadia Mono, Consolas"),
            FontSize = 11,
            Height = 168,
            MaxWidth = 1080,
            Margin = new Thickness(0, 14, 0, 0),
            VerticalScrollBarVisibility = ScrollBarVisibility.Auto,
            HorizontalScrollBarVisibility = ScrollBarVisibility.Auto,
            Visibility = _logVisible ? Visibility.Visible : Visibility.Collapsed,
            HorizontalAlignment = HorizontalAlignment.Stretch
        };
        return _logBox;
    }

    private UIElement BuildAbout(Effort e, bool hasSummary)
    {
        var stack = new StackPanel
        {
            HorizontalAlignment = HorizontalAlignment.Left
        };

        stack.Children.Add(new TextBlock { Text = "ABOUT THIS BUILD", Style = (Style)FindResource("H2") });
        if (hasSummary)
        {
            stack.Children.Add(new TextBlock
            {
                Text = e.Summary,
                TextWrapping = TextWrapping.Wrap,
                FontSize = 12.5,
                LineHeight = 19,
                HorizontalAlignment = HorizontalAlignment.Left
            });
        }

        return stack;
    }

    private UIElement? BuildProsCons(Effort e)
    {
        var works = e.Highlights ?? Array.Empty<string>();
        var cons = e.Blockers ?? Array.Empty<string>();
        if (works.Length == 0 && cons.Length == 0) return null;

        var grid = new Grid
        {
            HorizontalAlignment = HorizontalAlignment.Left,
            Margin = new Thickness(0, 18, 0, 0)
        };
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(28) });
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });

        if (works.Length > 0) grid.Children.Add(BuildList("WORKS", works, Brush("TextBrush")));

        if (cons.Length > 0)
        {
            var limits = BuildList("LIMITS", cons, Brush("TextBrush"));
            Grid.SetColumn(limits, works.Length > 0 ? 2 : 0);
            grid.Children.Add(limits);
        }

        return grid;
    }

    private UIElement BuildList(string header, string[] lines, Brush foreground)
    {
        var stack = new StackPanel { HorizontalAlignment = HorizontalAlignment.Stretch };
        stack.Children.Add(new TextBlock { Text = header, Style = (Style)FindResource("H2") });

        foreach (var line in lines.Take(4))
        {
            var grid = new Grid { Margin = new Thickness(0, 0, 0, 6) };
            grid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(12) });
            grid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });

            grid.Children.Add(new TextBlock
            {
                Text = "–",
                Foreground = ReferenceEquals(foreground, Brush("MutedBrush")) ? Brush("MutedBrush") : Brush("AccentBrush"),
                FontSize = 12
            });

            var body = new TextBlock
            {
                Text = line,
                TextWrapping = TextWrapping.Wrap,
                FontSize = 12,
                LineHeight = 18,
                Foreground = foreground
            };
            Grid.SetColumn(body, 1);
            grid.Children.Add(body);
            stack.Children.Add(grid);
        }

        if (lines.Length > 4)
            stack.Children.Add(new TextBlock
            {
                Text = "+" + (lines.Length - 4) + " more",
                Style = (Style)FindResource("Meta"),
                Margin = new Thickness(12, 0, 0, 0)
            });

        return stack;
    }

    private TextBlock FieldLabel(string text) => new()
    {
        Text = text,
        FontSize = 11,
        FontWeight = FontWeights.SemiBold,
        Foreground = Brush("MutedBrush"),
        Margin = new Thickness(0, 0, 0, 4)
    };

    private void BuildOptionsBlock()
    {
        var header = new DockPanel { LastChildFill = false };
        header.Children.Add(new TextBlock
        {
            Text = "OPTIONS · APPLIED AT LAUNCH",
            Style = (Style)FindResource("H2"),
            Margin = new Thickness(0)
        });

        var copyLog = new Button
        {
            Style = (Style)FindResource("Ghost"),
            Content = "Copy log",
            HorizontalAlignment = HorizontalAlignment.Right,
            IsEnabled = _log.Length > 0
        };
        copyLog.Click += (_, _) =>
        {
            if (_log.Length == 0) return;
            try { Clipboard.SetText(_log.ToString()); } catch { }
        };
        _copyLog = copyLog;
        DockPanel.SetDock(copyLog, Dock.Right);
        header.Children.Add(copyLog);

        var searchHost = new Grid
        {
            Width = 210,
            Margin = new Thickness(0, 0, 8, 0),
            VerticalAlignment = VerticalAlignment.Center
        };
        var optionSearch = new TextBox
        {
            Height = 26,
            Padding = new Thickness(8, 3, 8, 3),
            FontSize = 12,
            ToolTip = "Filter options by name, key or description"
        };
        AutomationProperties.SetName(optionSearch, "Search options");
        var optionHint = new TextBlock
        {
            Text = "Search options",
            IsHitTestVisible = false,
            Foreground = (Brush)FindResource("MutedBrush"),
            FontSize = 12,
            VerticalAlignment = VerticalAlignment.Center,
            Margin = new Thickness(11, 0, 0, 0)
        };
        optionSearch.TextChanged += (_, _) =>
        {
            optionHint.Visibility = string.IsNullOrEmpty(optionSearch.Text)
                ? Visibility.Visible
                : Visibility.Collapsed;
            FillOptionRows(optionSearch.Text);
        };
        searchHost.Children.Add(optionSearch);
        searchHost.Children.Add(optionHint);
        DockPanel.SetDock(searchHost, Dock.Right);
        header.Children.Add(searchHost);
        DetailPanel.Children.Add(header);

        _optionsHost = new StackPanel { Margin = new Thickness(0, 4, 0, 0), MaxWidth = 900, HorizontalAlignment = HorizontalAlignment.Left };
        DetailPanel.Children.Add(_optionsHost);
        FillOptionRows("");
    }

    private void FillOptionRows(string query)
    {
        if (_optionsHost is null || _effort is null) return;
        _optionsHost.Children.Clear();
        if (_flags.Count == 0)
        {
            _optionsHost.Children.Add(Muted("No documented flags found for this build."));
            return;
        }

        var needle = query.Trim();
        var matches = _flags.Where(f => needle.Length == 0
                                        || f.Label.Contains(needle, StringComparison.OrdinalIgnoreCase)
                                        || f.Key.Contains(needle, StringComparison.OrdinalIgnoreCase)
                                        || f.Desc.Contains(needle, StringComparison.OrdinalIgnoreCase))
                            .ToList();
        if (matches.Count == 0)
        {
            _optionsHost.Children.Add(Muted("No option matches \u201c" + needle + "\u201d."));
            return;
        }

        foreach (var flag in matches)
            _optionsHost.Children.Add(FlagRow(flag, _effort));
    }

    private UIElement FlagRow(FlagOption flag, Effort effort)
    {
        var stack = new StackPanel { Margin = new Thickness(0, 0, 0, 12) };

        var line = new DockPanel { LastChildFill = true };
        var box = new CheckBox
        {
            Style = (Style)FindResource("Check"),
            IsChecked = flag.IsChecked,
            Content = new TextBlock
            {
                Text = flag.Label,
                FontFamily = new FontFamily("Cascadia Mono, Consolas"),
                FontSize = 12
            },
            Margin = new Thickness(0)
        };

        if (!string.IsNullOrWhiteSpace(flag.Desc))
            box.ToolTip = flag.Desc;

        box.Checked += (_, _) => SaveFlag(flag, effort, true);
        box.Unchecked += (_, _) => SaveFlag(flag, effort, false);
        DockPanel.SetDock(box, Dock.Left);
        line.Children.Add(box);

        if (flag.Kind != FlagKind.Switch)
        {
            var valueBox = new TextBox
            {
                Text = flag.Value ?? "",
                Width = 150,
                HorizontalAlignment = HorizontalAlignment.Right,
                IsEnabled = flag.IsChecked
            };
            valueBox.TextChanged += (_, _) =>
            {
                flag.Value = valueBox.Text;
                _options[flag.Key + ":value"] = valueBox.Text;
                PortStore.SaveOptions(_settings, effort.Id, _options);
            };
            box.Checked += (_, _) => valueBox.IsEnabled = true;
            box.Unchecked += (_, _) => valueBox.IsEnabled = false;
            DockPanel.SetDock(valueBox, Dock.Right);
            line.Children.Add(valueBox);
        }

        stack.Children.Add(line);

        if (!string.IsNullOrWhiteSpace(flag.Desc))
        {
            stack.Children.Add(new TextBlock
            {
                Text = flag.Desc,
                Style = (Style)FindResource("Meta"),
                FontSize = 11.5,
                Margin = new Thickness(24, 3, 0, 0),
                MaxWidth = 620,
                HorizontalAlignment = HorizontalAlignment.Left
            });
        }

        return stack;
    }

    private void SaveFlag(FlagOption flag, Effort effort, bool on)
    {
        flag.IsChecked = on;
        _options[flag.Key] = on ? "1" : "0";
        PortStore.SaveOptions(_settings, effort.Id, _options);
    }

    // ---------------------------------------------------------------- actions

    private async void Primary_Click(object sender, RoutedEventArgs e)
    {
        // A manual port has nothing to download: its button opens the project instead.
        if (_effort is not null && _state is { IsReady: false }
            && (_recipe is null
                || string.Equals(_recipe.Source.Type, "manual", StringComparison.OrdinalIgnoreCase)
                || !RecipeStore.HasRecipe(_effort.Id)))
        {
            var page = _recipe?.WebUrl;
            if (string.IsNullOrWhiteSpace(page)) page = RepoWeb(_effort.Repo);
            if (!string.IsNullOrWhiteSpace(page)) OpenPath(page);
            return;
        }
        await PrimaryInstallOrLaunch();
    }

    private async Task PrimaryInstallOrLaunch()
    {
        if (_effort is null || _recipe is null) return;

        if (LinuxOnlyHere(_effort))
        {
            StatusText.Text = "This build is native to Linux; install and run it with ViceLauncher on Linux.";
            return;
        }

        if (_running)
        {
            StopCurrentProcess();
            return;
        }

        if (_busy) return;

        // Picking another release on the port card turns the button into Update; it must install
        // that release, with the same warning switching versions always carried.
        var pin = PinnedTag(_effort.Id);
        if (pin.Length > 0 && PortStore.PortExists(_settings, _effort.Id)
            && !string.Equals(pin, _state.InstalledRef ?? "", StringComparison.OrdinalIgnoreCase))
        {
            var confirm = new ConfirmWindow("Change version",
                $"Change {_effort.Name} from {UpdateChecker.Short(_state.InstalledRef ?? "not installed")} to {pin}?",
                "Changing versions can break saves, settings or the install. A save backup is taken " +
                "before the install.", "Change version")
            {
                Owner = this
            };
            confirm.ShowDialog();
            if (confirm.Confirmed) await InstallAsync();
            return;
        }

        if (!_state.IsReady && !_state.CanLaunch || (_state.Phase is "Failed" or "Cancelled" or "NotInstalled"))
        {
            await InstallAsync();
            return;
        }

        await LaunchAsync();
    }

    private async Task InstallAsync()
    {
        if (_busy) return;

        var effort = _effort;
        var recipe = _recipe;
        var row = _row;
        if (effort is null || recipe is null) return;
        if (LinuxOnlyHere(effort))
        {
            StatusText.Text = "This build is native to Linux; install and run it with ViceLauncher on Linux.";
            return;
        }
        if (string.IsNullOrWhiteSpace(_settings.GameFolder) || !Directory.Exists(_settings.GameFolder))
        {
            StatusText.Text = "Set your GTA VI folder in Settings first.";
            return;
        }

        // Blocking, before a long build starts: a full disk used to fail halfway through.
        var disk = DiskCheck.Check(_settings, recipe);
        if (!disk.Ok)
        {
            StatusText.Text = disk.Message;
            AppendLog(disk.Message);
            Dialog.Info(this, "Not enough space", disk.Message);
            return;
        }

        // Work on a copy of the state: the user may select another port while this runs.
        var state = PortStore.LoadState(_settings, effort.Id);
        var wasInstalled = state.IsReady || state.CanLaunch;
        var phaseBefore = state.Phase;
        state.Phase = "Fetching";
        PortStore.SaveState(_settings, effort.Id, state);

        // An update or reinstall can replace the port's files; the saves get a backup first.
        try
        {
            var backup = SaveManager.Backup(_settings, effort.Id, recipe, "before update", _settings.AutoSaveKeep);
            if (backup is not null)
                AppendLog("Save backup kept before the update: " + backup.SizeText + ".");
        }
        catch (Exception ex)
        {
            AppendLog("Could not back up the saves before the update: " + ex.Message);
        }

        _busy = true;
        _installingId = effort.Id;
        _installCts = new CancellationTokenSource();
        _log.Clear();
        _logVisible = false;
        AppendLog("Installing " + effort.Name + " from " + effort.Repo);
        UpdateActions();
        var act = ActivityCenter.Shared.Start(
            (wasInstalled ? "Updating " : "Installing ") + effort.Name, "Preparing the download…");

        var engine = new InstallEngine(_settings, effort, recipe);
        var progress = new Progress<InstallProgress>(p =>
        {
            // The rail keeps its bar wherever the user has clicked; the card only when this port is
            // the one on screen. The app-wide task bar always shows it.
            row?.SetPhase(p.Phase.ToString());
            ShowRowProgress(effort.Id, p);
            ActivityCenter.Shared.Update(act, p.Percent, p.Detail);
            if (ReferenceEquals(_effort, effort)) UpdateProgress(p);
        });

        var log = new Action<string>(line => Dispatcher.BeginInvoke(new Action(() => AppendLog(line))));

        try
        {
            state = await Task.Run(() => engine.InstallAsync(state, progress, log, _installCts.Token));
            PortStore.SaveState(_settings, effort.Id, state);
            row?.Update(state, effort);
            ActivityCenter.Shared.Complete(act,
                (wasInstalled ? "Updated " : "Installed ") + effort.Name
                + (string.IsNullOrWhiteSpace(engine.ReleaseTag) ? "" : " — " + engine.ReleaseTag));

            if (ReferenceEquals(_effort, effort))
            {
                _state = state;
                _ = RescanFlagsAsync();
                UpdateProgress(new InstallProgress(Phase.Ready, 100, "Installed · " + Ago(state.InstalledAt ?? DateTime.UtcNow)));
                StatusText.Text = effort.Name + " is installed.";
                if (_uninstall is not null) _uninstall.Visibility = Visibility.Visible;
                row?.SetUnknown();
                _ = CheckPortUpdatesAsync();
                ScanInstalledFiles(state, effort);
            }
            else
            {
                StatusText.Text = effort.Name + " finished installing.";
            }

            if (wasInstalled) ShowPortUpdateNotes(effort, engine);
        }
        catch (OperationCanceledException)
        {
            ActivityCenter.Shared.Cancel(act, "Cancelled");
            state.FailInstall("Cancelled.", phaseBefore);
            PortStore.SaveState(_settings, effort.Id, state);
            row?.Update(state, effort);
            _logVisible = true;
            AppendLog("Cancelled.");
            if (ReferenceEquals(_effort, effort))
            {
                _state = state;
                UpdateProgress(new InstallProgress(Phase.Cancelled, null,
                    state.IsReady ? "Cancelled. The installed build still runs." : "Cancelled."));
                if (state.IsReady)
                    StatusText.Text = "Update cancelled. The installed build still runs.";
            }
        }
        catch (Exception ex)
        {
            ActivityCenter.Shared.Fail(act, ex.Message);
            state.FailInstall(ex.Message, phaseBefore);
            PortStore.SaveState(_settings, effort.Id, state);
            row?.Update(state, effort);
            _logVisible = true;
            AppendLog("FAILED: " + ex.Message);
            if (ReferenceEquals(_effort, effort))
            {
                _state = state;
                UpdateProgress(new InstallProgress(Phase.Failed, null, ex.Message));
                // An update that fails leaves the build that was already working in place.
                StatusText.Text = state.IsReady
                    ? "Update failed: " + ex.Message + " The installed build still runs."
                    : "Install failed: " + ex.Message;

                var failure = FailureClassifier.ClassifyInstall(ex.Message);
                if (failure.OfferIssue) OfferIssue("Install failed", effort, ex.Message);
                else ShowInstallFailure(effort, ex.Message, failure);
            }
        }
        finally
        {
            _busy = false;
            ShowRowProgress(effort.Id, null);
            _installingId = null;
            _installCts?.Dispose();
            _installCts = null;
            SaveInstallLog(effort);
            _portSizes.Remove(effort.Id);
            LoadPortSizes();
            if (ReferenceEquals(_effort, effort)) UpdateActions();
            RefreshVisible();
        }
    }

    /// <summary>After a port updated: its release notes, rendered from markdown.</summary>
    private void ShowPortUpdateNotes(Effort effort, InstallEngine engine)
    {
        try
        {
            var tag = engine.ReleaseTag;
            var subtitle = string.IsNullOrWhiteSpace(tag) ? "Here is what changed." : "Updated to " + tag;
            var foot = string.IsNullOrWhiteSpace(tag) ? "Updated" : "Updated • " + tag;
            var window = new WhatsNewWindow("What's new in " + effort.Name, subtitle, engine.ReleaseNotes,
                                            engine.ReleaseUrl, foot) { Owner = this };
            window.Show();
        }
        catch (Exception ex)
        {
            DebugLog.Write("app", "port update notes: " + ex.Message);
        }
    }

    private async Task CheckPortUpdatesAsync()
    {
        if (_portsChecking) return;
        var rows = _rows.ToList();

        var installed = new List<PortRow>();
        foreach (var row in rows)
        {
            var state = PortStore.LoadState(_settings, row.Effort.Id);
            if (state.IsReady || state.CanLaunch) installed.Add(row);
            else row.SetUnknown();
        }

        _portsChecked = 0;
        _portsOutdated = 0;
        _portsUnknown = 0;

        if (installed.Count == 0)
        {
            UpdateSummary();
            return;
        }

        foreach (var row in installed) row.SetChecking();

        _portsChecking = true;
        ShowCheck(true, $"Checking {installed.Count} installed ports…");
        StatusText.Text = $"Checking {installed.Count} installed ports for updates…";
        var act = ActivityCenter.Shared.Start("Checking for port updates",
            $"Checking {installed.Count} installed ports…");
        void NoteProgress()
        {
            var pct = installed.Count > 0 ? Math.Min(100, _portsChecked * 100.0 / installed.Count) : 100;
            ActivityCenter.Shared.Update(act, pct, $"Checked {_portsChecked} of {installed.Count} ports");
        }

        using var gate = new System.Threading.SemaphoreSlim(3);

        var checks = installed.Select(async row =>
        {
            await gate.WaitAsync();
            try
            {
                var state = PortStore.LoadState(_settings, row.Effort.Id);
                var recipe = RecipeStore.Load(row.Effort.Id);

                // A pinned port is not behind: it installs the release the user chose.
                var pinned = PinnedTag(row.Effort.Id);
                if (pinned.Length > 0)
                {
                    await Dispatcher.InvokeAsync(() =>
                    {
                        row.SetUpdate(false, "", pinned, pinned + " · pinned", "Pinned to " + pinned);
                        _portsChecked++;
                        NoteProgress();
                        if (ReferenceEquals(_effort, row.Effort)) BuildDetail();
                    });
                    return;
                }

                if (string.IsNullOrWhiteSpace(recipe.Repo))
                {
                    await Dispatcher.InvokeAsync(() =>
                    {
                        row.SetUnknown();
                        _portsChecked++;
                        _portsUnknown++;
                        NoteProgress();
                    });
                    return;
                }

                var status = await UpdateChecker.CheckAsync(row.Effort, recipe, state,
                    PathService.PortDir(_settings, row.Effort.Id), CancellationToken.None);

                await Dispatcher.InvokeAsync(() =>
                {
                    if (status is null) row.SetUnknown();
                    else row.SetUpdate(status.Available, status.Url, status.LatestRef, status.VersionLine, status.VersionDetail);

                    DebugLog.Write("updates", row.Effort.Id + ": " + (status is null
                        ? "could not check"
                        : (status.Available ? "behind · " : "current · ") + status.VersionLine));

                    if (status is null) _portsUnknown++;
                    else if (status.Available) _portsOutdated++;
                    _portsChecked++;
                    NoteProgress();

                    if (ReferenceEquals(_effort, row.Effort)) BuildDetail();
                });
            }
            catch
            {
                await Dispatcher.InvokeAsync(() =>
                {
                    row.SetUnknown();
                    _portsChecked++;
                    _portsUnknown++;
                    NoteProgress();
                });
            }
            finally
            {
                gate.Release();
            }
        });

        await Task.WhenAll(checks);

        _portsChecking = false;
        ShowCheck(false, null);
        ActivityCenter.Shared.Complete(act,
            $"{_portsChecked} port(s) checked · {_portsOutdated} need update"
            + (_portsUnknown > 0 ? $" · {_portsUnknown} unknown" : ""));
        UpdateSummary();
        DebugLog.Write("updates", "ports: checked=" + _portsChecked + " behind=" + _portsOutdated
                                  + " unknown=" + _portsUnknown);

        if (_settings.AutoUpdatePorts && !_suppressAutoUpdate && !_queueRunning) await AutoUpdatePortsAsync();
    }

    private async Task AutoUpdatePortsAsync()
    {
        if (_queueRunning || _autoUpdating || _busy || _running) return;

        var outdated = _rows.Where(r => r.NeedsUpdate).ToList();
        if (outdated.Count == 0) return;

        _autoUpdating = true;
        var updated = 0;
        try
        {
            foreach (var row in outdated)
            {
                if (_busy || _running) break;

                StatusText.Text = "Updating " + row.Name + " automatically…";
                PortList.SelectedItem = row;
                await Task.Delay(150);
                await InstallAsync();
                updated++;
            }
        }
        finally
        {
            _autoUpdating = false;
        }

        if (updated > 0 && !IsVisible)
        {
            EnsureTray(announce: false);
            _notifier?.Notify("Ports updated",
                updated == 1 ? "One port was updated in the background." : $"{updated} ports were updated in the background.");
        }
    }

    private void UpdateSummary()
    {
        if (_portsChecking) return;

        var parts = new List<string>();
        if (_portsChecked > 0)
        {
            if (_portsOutdated > 0)
                parts.Add($"{_portsOutdated} of {_portsChecked} installed ports need an update");
            else if (_portsUnknown > 0)
                parts.Add($"{_portsChecked - _portsUnknown} ports up to date, {_portsUnknown} could not be checked");
            else
                parts.Add($"all {_portsChecked} installed ports up to date");
        }

        if (_appChecked)
            parts.Add(_appOutdated ? "app update available" : "app up to date");

        if (parts.Count == 0) return;

        var text = string.Join(" · ", parts) + " · checked just now";
        StatusText.Text = char.ToUpperInvariant(text[0]) + text[1..];
    }

    /// <summary>After an automatic update, the notes of the release this version replaced.</summary>
    private void ShowPendingUpdateNotes()
    {
        var notes = PendingNotesStore.Take(AppUpdater.Current);
        if (notes is null) return;
        var window = new WhatsNewWindow(notes) { Owner = this };
        window.Show();
    }

    private async Task CheckAppUpdateAsync()
    {
        if (_appRelease is not null)
        {
            _appChecked = true;
            _appOutdated = true;
            UpdateSummary();
            return;
        }

        var act = ActivityCenter.Shared.Start("Checking for app update", "Looking for the latest release…");
        try
        {
            var release = await AppUpdater.LatestAsync(CancellationToken.None);
            _appChecked = true;

            if (release is null)
            {
                _appOutdated = false;
                DebugLog.Write("updates", "app: up to date");
                ActivityCenter.Shared.Complete(act, "ViceLauncher is up to date");
                UpdateSummary();
                return;
            }

            _appOutdated = true;
            _appRelease = release;
            ActivityCenter.Shared.Complete(act, "ViceLauncher " + release.Tag + " is available");
            DebugLog.Write("updates", "app: " + release.Tag + " available (" + release.AssetName + ")");
            Dispatcher.Invoke(() =>
            {
                AppUpdateButton.Content = "Update launcher · " + release.Tag;
                // A portable copy would install a second app beside itself; only the installed one updates.
                AppUpdateButton.Visibility = IsInstalledCopy() ? Visibility.Visible : Visibility.Collapsed;
                UpdateSummary();
            });

            if (_settings.AutoUpdateApp && IsInstalledCopy() && !_busy && !_running)
            {
                var dlAct = ActivityCenter.Shared.Start("Downloading ViceLauncher " + release.Tag,
                    "Starting the download…");
                try
                {
                    AppendLog("Installing ViceLauncher " + release.Tag + " automatically…");
                    var started = System.Diagnostics.Stopwatch.StartNew();
                    var progress = new Progress<double>(p => ActivityCenter.Shared.Update(dlAct, p,
                        $"Downloading ViceLauncher {release.Tag} — {p:0}%{TransferEta.Suffix(p / 100.0, started.Elapsed)}"));
                    var setup = await AppUpdater.DownloadAsync(release, progress, CancellationToken.None);
                    ActivityCenter.Shared.Complete(dlAct, "Installing ViceLauncher " + release.Tag + "…");
                    // The new version reads this and shows what changed; it is the only popup an
                    // automatic update gets.
                    PendingNotesStore.Save(release);
                    AppUpdater.ApplyAndRestart(setup);
                    Application.Current.Shutdown();
                }
                catch (Exception ex)
                {
                    ActivityCenter.Shared.Fail(dlAct, ex.Message);
                    AppendLog("Automatic update failed: " + ex.Message);
                }
            }
        }
        catch
        {
            _appChecked = true;
            ActivityCenter.Shared.Fail(act, "Could not check for app updates");
            DebugLog.Write("updates", "app: could not check");
            UpdateSummary();
        }
    }

    private static bool IsInstalledCopy()
    {
        var exe = Environment.ProcessPath;
        var installDir = Path.Combine(
            Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData),
            "Programs", "ViceLauncher");
        return exe is not null && exe.StartsWith(installDir, StringComparison.OrdinalIgnoreCase);
    }

    private void AppUpdate_Click(object sender, RoutedEventArgs e)
    {
        if (_appRelease is null) return;

        if (_running || _busy)
        {
            Dialog.Info(this, "Stop the port first",
                "Updating ViceLauncher restarts it, which would close the game.");
            return;
        }

        var dialog = new AppUpdateWindow(_appRelease) { Owner = this };
        dialog.ShowDialog();

        BuildDetail();
        if (dialog.Updated)
        {
            AppendLog("Updating to " + _appRelease.Tag + " and restarting…");
            Application.Current.Shutdown();
        }
    }

    private async void UpdateNow_Click(object sender, RoutedEventArgs e)
    {
        if (_busy || _running)
        {
            StatusText.Text = _running
                ? "A port is running. Stop it before updating."
                : "An install is already running; wait for it to finish.";
            return;
        }
        await InstallAsync();
    }

    private void SaveInstallLog(Effort effort)
    {
        try
        {
            var dir = PathService.LogsDir(_settings, effort.Id);
            Directory.CreateDirectory(dir);
            File.WriteAllText(Path.Combine(dir, $"install-{DateTime.Now:yyyyMMdd-HHmmss}.log"), _log.ToString());
        }
        catch
        {
            // the install result matters more than the log file
        }
    }

    private void InstallToolchain_Click(object sender, RoutedEventArgs e)
    {
        var args = Toolchain.HasCargo
            ? Toolchain.BuildToolsWinget
            : "install --id Rustlang.Rustup -e --accept-package-agreements --accept-source-agreements";

        try
        {
            Process.Start(new ProcessStartInfo("winget", args)
            {
                UseShellExecute = true,
                Verb = "runas"
            });
            AppendLog("Started the installer. Approve the Windows prompt, then press Retry install.");
            StatusText.Text = "Installer started — approve the Windows prompt, then press Retry install.";
            AppendLog("Command: winget " + args);
        }
        catch (Exception ex)
        {
            StatusText.Text = "Could not start the installer: " + ex.Message;
            AppendLog("Fix manually: winget " + args);
        }
    }

    private async void Repair_Click(object sender, RoutedEventArgs e)
    {
        if (_effort is null || _recipe is null) return;
        if (_busy || _running)
        {
            StatusText.Text = "Stop the port first, then repair it.";
            return;
        }

        var effort = _effort;
        var recipe = _recipe;
        var state = PortStore.LoadState(_settings, effort.Id);

        _busy = true;
        var act = ActivityCenter.Shared.Start("Repairing " + effort.Name, "Checking game files…");
        UpdateActions();
        StatusText.Text = "Repairing " + effort.Name + "…";
        if (ReferenceEquals(_effort, effort))
        {
            if (_bar is not null)
            {
                _bar.Visibility = Visibility.Visible;
                _bar.IsIndeterminate = true;
                _bar.Value = 0;
            }
            if (_phaseText is not null)
            {
                _phaseText.Text = "Checking game files…";
                _phaseText.Visibility = Visibility.Visible;
                _phaseText.Foreground = Brush("MutedBrush");
            }
        }
        try
        {
            var log = new Action<string>(line => Dispatcher.BeginInvoke(new Action(() =>
            {
                AppendLog(line);
                var shortLine = line.Length > 100 ? line[..100] : line;
                ActivityCenter.Shared.Update(act, null, shortLine);
                if (ReferenceEquals(_effort, effort) && _phaseText is not null)
                {
                    _phaseText.Text = shortLine;
                    _phaseText.Visibility = Visibility.Visible;
                    _phaseText.Foreground = Brush("MutedBrush");
                }
            })));
            var result = await PortTools.RepairAsync(_settings, effort.Id, recipe, state, log, CancellationToken.None);
            var fixedCount = result.Linked + result.Copied;
            var text = fixedCount == 0
                ? "every game file for this port is already in place."
                : $"re-linked {result.Linked} and copied {Count(result.Copied, "missing file")}.";
            StatusText.Text = "Repair: " + text;
            ActivityCenter.Shared.Complete(act, "Repair finished");
            AppendLog("Repair: " + text);

            if (_effort?.Id == effort.Id)
            {
                _state = state;
                _row?.Update(state, effort);
                LoadPortSizes();
            }
        }
        catch (Exception ex)
        {
            ActivityCenter.Shared.Fail(act, ex.Message);
            DebugLog.Write("error", "repair: " + ex);
            StatusText.Text = "Repair failed: " + ex.Message;
            AppendLog("Repair failed: " + ex.Message);
        }
        finally
        {
            _busy = false;
            if (ReferenceEquals(_effort, effort))
            {
                if (_bar is not null)
                {
                    _bar.Visibility = Visibility.Collapsed;
                    _bar.IsIndeterminate = false;
                }
                if (_phaseText is not null) _phaseText.Visibility = Visibility.Collapsed;
            }
            UpdateActions();
        }
    }

    private async void Uninstall_Click(object sender, RoutedEventArgs e)
    {
        var effort = _effort;
        if (effort is null) return;

        if (_busy || _running)
        {
            StatusText.Text = "Stop the port first, then uninstall it.";
            return;
        }

        var answer = Dialog.Confirm(this, $"Remove {effort.Name} from this PC?",
            "This permanently deletes its workspace (the port's files, its downloaded release and its saves). "
            + "Once removed it is gone forever and cannot be recovered. Your GTA VI folder is never touched.",
            "Remove", destructive: true);
        if (!answer) return;

        var dir = PathService.PortDir(_settings, effort.Id);
        var row = _rows.FirstOrDefault(r => string.Equals(r.Effort.Id, effort.Id, StringComparison.OrdinalIgnoreCase)) ?? _row;
        var act = ActivityCenter.Shared.Start("Uninstalling " + effort.Name, "Counting files…");

        void ShowCard(string detail, double? percent)
        {
            if (!ReferenceEquals(_effort, effort)) return;
            if (_bar is not null)
            {
                _bar.Visibility = Visibility.Visible;
                if (percent is null)
                {
                    _bar.IsIndeterminate = true;
                    _bar.Value = 0;
                }
                else
                {
                    _bar.IsIndeterminate = false;
                    _bar.Value = Math.Clamp(percent.Value, 0, 100);
                }
            }
            if (_phaseText is not null)
            {
                _phaseText.Text = detail;
                _phaseText.Visibility = Visibility.Visible;
                _phaseText.Foreground = Brush("MutedBrush");
            }
        }

        _busy = true;
        _uninstallingId = effort.Id;
        UpdateActions();
        row?.SetInstallProgress(true, 0, true, "Counting files…");
        ShowCard("Counting files…", null);

        var progress = new Progress<DeleteProgress>(d =>
        {
            var pct = d.Total > 0 ? Math.Min(100, d.Done * 100.0 / d.Total) : (double?)null;
            var detail = d.Total > 0 ? $"Removing files — {d.Done} of {d.Total}" : d.Detail;
            ActivityCenter.Shared.Update(act, pct, detail);
            row?.SetInstallProgress(true, pct ?? 0, pct is null, detail);
            ShowCard(detail, pct);
        });

        try
        {
            if (Directory.Exists(dir) || File.Exists(dir))
            {
                // git marks pack files read-only, and one of those makes the delete fail halfway
                // through, leaving a port that looks uninstalled but is not.
                await FsUtil.DeleteTreeAsync(dir, progress);
            }
            ActivityCenter.Shared.Complete(act, "Removed " + effort.Name);

            var fresh = new PortState();
            row?.Update(fresh, effort);
            row?.SetUnknown();
            _portSizes.Remove(effort.Id);
            LoadPortSizes();
            _log.Clear();
            _logVisible = false;

            var gone = !Directory.Exists(dir);
            DebugLog.Write("app", "uninstall " + effort.Id + " — " + dir + " removed=" + gone);
            StatusText.Text = gone
                ? effort.Name + " uninstalled — its folder, links and downloads are gone."
                : effort.Name + " is partly removed — some files in " + dir + " were in use.";

            if (ReferenceEquals(_effort, effort))
            {
                _state = fresh;
                BuildDetail();
            }
            RefreshVisible();
        }
        catch (Exception ex)
        {
            ActivityCenter.Shared.Fail(act, ex.Message);
            DebugLog.Write("error", "uninstall: " + ex);
            Dialog.Info(this, "Could not remove it", ex.Message);
        }
        finally
        {
            _busy = false;
            _uninstallingId = null;
            row?.SetInstallProgress(false, 0, false, "");
            if (ReferenceEquals(_effort, effort))
            {
                if (_bar is not null)
                {
                    _bar.Visibility = Visibility.Collapsed;
                    _bar.IsIndeterminate = false;
                }
                if (_phaseText is not null) _phaseText.Visibility = Visibility.Collapsed;
            }
            UpdateActions();
        }
    }

    private async Task RescanFlagsAsync()
    {
        var effort = _effort;
        var recipe = _recipe;
        if (effort is null || recipe is null) return;

        try
        {
            var readme = await FlagScanner.FetchReadmeAsync(recipe, CancellationToken.None);

            if (!ReferenceEquals(_effort, effort) || !ReferenceEquals(_recipe, recipe)) return;

            // No README: keep the list we already had rather than shrink to the recipe.
            if (string.IsNullOrWhiteSpace(readme))
            {
                if (!PortStore.FlagCacheExists(_settings, effort.Id))
                    PortStore.SaveFlagCache(_settings, effort.Id, recipe.Flags);
                return;
            }

            var merged = FlagScanner.Scan(recipe, readme);
            _flags.Clear();
            _flags.AddRange(merged);

            foreach (var flag in _flags)
            {
                var on = _options.TryGetValue(flag.Key, out var stored)
                    ? stored == "1"
                    : string.Equals(flag.Default, "1", StringComparison.Ordinal)
                      || (flag.Kind == FlagKind.Env && !string.IsNullOrWhiteSpace(flag.Default));
                flag.IsChecked = on;
                if (flag.Kind != FlagKind.Switch && string.IsNullOrWhiteSpace(flag.Value))
                    flag.Value = flag.Default;
            }

            PortStore.SaveFlagCache(_settings, effort.Id, _flags);
            if (_optionsHost is not null)
            {
                _optionsHost.Children.Clear();
                foreach (var flag in _flags) _optionsHost.Children.Add(FlagRow(flag, effort));
            }
        }
        catch
        {
            // the recipe list is still usable
        }
    }

    private void StopCurrentProcess()
    {
        try { _runCts?.Cancel(); } catch { }
        // Killing the tree here makes Stop immediate and total even if the child ignores the token.
        try { _currentProcess?.Kill(true); } catch { }
    }

    private async Task LaunchAsync(bool noMods = false)
    {
        var effort = _effort;
        var recipe = _recipe;
        var state = _state;
        if (effort is null || recipe is null) return;
        if (effort.Private)
        {
            StatusText.Text = "This build is private: there is nothing to install or launch.";
            return;
        }
        if (LinuxOnlyHere(effort))
        {
            StatusText.Text = "This build is native to Linux; install and run it with ViceLauncher on Linux.";
            return;
        }

        // The recipe is the source of truth: an install made by an older build keeps a stale path.
        var exe = InstallEngine.ResolvePath(_settings, effort.Id, recipe.Run.Exe);
        if (string.IsNullOrWhiteSpace(exe) || !File.Exists(exe)) exe = state.Exe;
        if (string.IsNullOrWhiteSpace(exe) || !File.Exists(exe))
        {
            // A release can rename or move its binary between versions; find the real one instead of failing.
            var discovered = FindPortExecutable(effort);
            if (discovered is not null)
            {
                exe = discovered;
                AppendLog("Auto-fix: the recipe path was missing, using " + Path.GetFileName(discovered) + " from the port folder.");
            }
        }
        if (string.IsNullOrWhiteSpace(exe) || !File.Exists(exe))
        {
            StatusText.Text = "No executable for this port yet. Install it first.";
            return;
        }

        var work = InstallEngine.ResolvePath(_settings, effort.Id, recipe.Run.WorkingDir)
                   ?? state.WorkDir
                   ?? PathService.PortDir(_settings, effort.Id);

        var gameDir = PathService.GameDir(_settings, effort.Id);
        var gameExe = InstallEngine.FindGameExe(gameDir);
        if (gameExe is not null && InstallEngine.Is32BitProgram(gameExe))
        {
            var realGame = InstallEngine.FindRealGameExe(_settings.GameFolder);
            if (realGame is not null)
            {
                AppendLog($"Auto-fix: {Path.GetFileName(gameExe)} in the chosen folder is a 32-bit installer or repack " +
                          $"shortcut, so this run uses the 64-bit game at {realGame}.");
                gameExe = realGame;
            }
            else
            {
                var msg = $"{Path.GetFileName(gameExe)} in the chosen game folder is a 32-bit program (an installer or " +
                          "repack shortcut), but the ports only load the 64-bit game. Choose the folder that holds the " +
                          "real game_scarlett_master.exe (about 115 MB).";
                StatusText.Text = msg;
                AppendLog("Cannot launch: " + msg);
                return;
            }
        }
        string args;
        try
        {
            args = Runner.BuildArgs(recipe, _flags, gameDir, gameExe);
        }
        catch (Exception ex)
        {
            StatusText.Text = ex.Message;
            AppendLog("Cannot launch: " + ex.Message);
            return;
        }

        var env = Runner.BuildEnv(_flags);
        foreach (var pair in PortTools.LaunchEnv(_settings, effort.Id, recipe))
            env[pair.Key] = pair.Value;
        // The larp core's own switch: the port starts with its mods folder ignored.
        if (noMods) env["LARP_NO_MODS"] = "1";
        // Not every core reads that switch, so the folder is moved aside for this run and put back after.
        var parkedMods = noMods ? ModInstaller.ParkMods(_settings, effort.Id) : null;
        if (parkedMods is { Count: > 0 })
            AppendLog("Starting without mods: " + string.Join(", ", parkedMods.Select(Path.GetFileName)) + " parked for this run.");

        var preset = PortTools.ActivePreset(_settings, recipe, effort.Id);
        if (preset is not null)
        {
            AppendLog("Preset: " + preset.Name);

            var extra = PortTools.LaunchArgs(_settings, recipe, effort.Id);
            if (extra.Length > 0) args = args.Length > 0 ? args + " " + extra : extra;
        }

        var marshal = new Action<string>(line =>
            Dispatcher.BeginInvoke(new Action(() => AppendLog(line))));
        _running = true;
        await SyncSharedSavesAsync(effort, recipe, marshal, push: false);

        if (_settings.AutoSaveBackups && _settings.AutoSaveBefore)
        {
            try
            {
                var backup = SaveManager.Backup(_settings, effort.Id, recipe, "before play", _settings.AutoSaveKeep);
                if (backup is not null)
                    AppendLog("Save backup kept before play: " + backup.SizeText + ".");
            }
            catch (Exception ex)
            {
                AppendLog("Could not back up the saves: " + ex.Message);
            }
        }

        _launchOwner = effort;
        SetRowRunning(effort.Id, true);
        _runCts = new CancellationTokenSource();
        var startedAt = DateTime.UtcNow;
        _session?.Dispose();
        // Always running while a port runs: the console's live frame-rate card reads it too. The
        // report is only written when session reports are on.
        _session = new SessionRecorder(_settings, effort, state.InstalledRef ?? state.Phase, _rig);
        state.Runs++;
        state.LastRunUtc = DateTime.UtcNow;
        NoteRun(effort.Id);
        if (_settings.MinimiseOnLaunch)
        {
            WindowState = WindowState.Minimized;
            _autoMinimised = true;
        }

        if (_settings.ShowConsole)
        {
            _console?.CloseWithoutPrompt();
            // Deliberately not owned by this window: an owned window is minimised along with its owner,
            // so the console would vanish whenever the main window is minimised. It stays a window of
            // its own, and OnClosingCleanup closes it when the launcher closes.
            _console = new ConsoleWindow(effort.Name, _rig.VramGb, _rig.RamGb, StopCurrentProcess, _session,
                                         _rig.GpuName, _rig.Cpu, state.InstalledRef ?? state.Phase);
            _console.Show();
        }
        UpdateActions();
        SetLaunchStatus("Starting…");

        LaunchAttempt? attempt = null;
        try
        {
            attempt = await RunOnceAsync(exe, work, args, env);

            // A fast failure with a command-line complaint: these packages often ship a launcher and a
            // separate engine binary. Retry once against the engine, which is what runs a title.
            if (attempt.ExitCode != 0 && attempt.Elapsed < TimeSpan.FromSeconds(25))
            {
                var retry = FindEngineFallback(effort, attempt.Output, exe);
                if (retry is not null)
                {
                    AppendLog("Auto-fix: that command was rejected, so this build runs its engine directly. Starting "
                              + Path.GetFileName(retry.Value.Exe) + " run …");
                    attempt = await RunOnceAsync(retry.Value.Exe, work, retry.Value.Args, env);
                }
            }

            // Some builds want the game executable on the command line unless they sit inside the game folder.
            if (attempt.ExitCode != 0 && attempt.Elapsed < TimeSpan.FromSeconds(25) &&
                attempt.Output.Contains("beside this program", StringComparison.OrdinalIgnoreCase))
            {
                var argGameExe = InstallEngine.FindGameExe(PathService.GameDir(_settings, effort.Id));
                if (argGameExe is not null)
                {
                    AppendLog("Auto-fix: this build needs the game executable as an argument. Retrying with it.");
                    attempt = await RunOnceAsync(exe, work, $"play \"{argGameExe}\"", env);
                }
            }

            state.Phase = "Stopped";
            await SyncSharedSavesAsync(effort, recipe, marshal, push: true);

            var failure = attempt.ExitCode == 0
                ? null
                : FailureClassifier.Classify(attempt.ExitCode, attempt.Output);

            var report = PortTools.WriteRunReport(_settings, effort.Id, effort.Name,
                attempt.ExitCode, attempt.Elapsed,
                exe + (args.Length > 0 ? " " + args : ""), env,
                failure?.Reason ?? "exited normally",
                FailureClassifier.Tail(attempt.Output, 300));
            if (report.Length > 0) AppendLog("Run report: " + report);

            if (attempt.Window is not null)
            {
                SetLaunchStatus("Running · " + attempt.Window);
                StatusText.Text = "Game window: " + attempt.Window;
            }
            else if (attempt.ExitCode == 0)
            {
                SetLaunchStatus("Closed");
            }
            else if (failure is not null)
            {
                var reason = failure.Reason.Length > 1
                    ? char.ToUpperInvariant(failure.Reason[0]) + failure.Reason[1..]
                    : failure.Reason;

                SetLaunchStatus(failure.OfferIssue
                    ? $"Exited after {attempt.Elapsed.TotalSeconds:0}s (code {attempt.ExitCode})"
                    : reason);
                ExplainFailure(attempt.Output);

                if (failure.OfferIssue)
                {
                    var lastLine = FailureClassifier.Strip(attempt.Output)
                        .Split('\n')
                        .Select(l => l.Trim())
                        .LastOrDefault(l => l.Length > 0) ?? "no output";
                    OfferIssue("Launch failed", effort, $"Exit code {attempt.ExitCode}: {lastLine}");
                }
                else
                {
                    ShowPortFailure(effort, attempt, failure);
                }
            }
        }
        catch (OperationCanceledException)
        {
            AppendLog("Stopped.");
            state.Phase = "Stopped";

            await SyncSharedSavesAsync(effort, recipe, marshal, push: true);
            var stoppedReport = PortTools.WriteRunReport(_settings, effort.Id, effort.Name, -1,
                DateTime.UtcNow - startedAt, exe + (args.Length > 0 ? " " + args : ""), env,
                "stopped by you", FailureClassifier.Tail(LogTail(300), 300));
            if (stoppedReport.Length > 0) AppendLog("Run report: " + stoppedReport);

            _console?.MarkStopped();
        }
        catch (System.ComponentModel.Win32Exception ex)
        {
            // AppLocker, antivirus or a 32-bit exe on ARM: Windows refused the start before the port ran.
            AppendLog("Windows refused to start it: " + ex.Message);
            _logVisible = true;
            RefreshLogBox();
            StatusText.Text = "Windows refused to start " + effort.Name + ": " + ex.Message;
            AppendLog("That is a permission, policy or architecture problem on this PC, not a launcher bug. " +
                      "An antivirus or AppLocker rule can block it; so can running an x86 build on ARM.");
            _console?.MarkFinished(-1);
        }
        catch (Exception ex)
        {
            AppendLog("Could not start: " + ex.Message);
            _logVisible = true;
            RefreshLogBox();
            StatusText.Text = "Launch failed: " + ex.Message;
            ExplainFailure(ex.Message);
            OfferIssue("Launch failed", effort, ex.Message);
            _console?.MarkFinished(-1);
        }
        finally
        {
            ModInstaller.UnparkMods(parkedMods);
            if (attempt is not null) _console?.MarkFinished(attempt.ExitCode);

            _running = false;
            SetRowRunning(effort.Id, false);
            _launchOwner = null;
            _currentProcess = null;
            _runCts?.Dispose();
            _runCts = null;

            // The launcher minimised itself for the game; bring it back so the pad has a window to
            // drive again. A manual minimise during the run is restored too, which is harmless.
            if (_autoMinimised)
            {
                _autoMinimised = false;
                if (WindowState == WindowState.Minimized) WindowState = WindowState.Normal;
                Activate();
            }

            var changed = InstallEngine.VerifyGameFolder(state);
            if (changed.Count > 0)
            {
                var names = string.Join(", ", changed.Take(3));
                AppendLog($"WARNING: {Count(changed.Count, "game file")} changed since the last check: {names}");
                StatusText.Text = $"{Count(changed.Count, "game file")} changed - the port wrote through a link.";
                if (!string.IsNullOrWhiteSpace(state.GameRoot))
                    state.Snapshot = Hardlinker.Snapshot(state.GameRoot!);
            }

            if (attempt is not null && attempt.Window is null && attempt.ExitCode != 0)
                _logVisible = true;

            SaveLaunchLog(effort);

            // The session's own time is what gets logged; a cancelled run has no attempt to ask.
            var played = attempt is not null
                ? attempt.Elapsed.TotalSeconds
                : Math.Max(0, (DateTime.UtcNow - startedAt).TotalSeconds);
            state.PlaytimeSeconds += (long)Math.Max(0, played);
            if (_settings.ShareData == true && state.PlaytimeSeconds > 0)
            {
                BoardClient.ReportPlaytime(_settings, effort.Id, effort.Name,
                    string.Join("/", effort.Gpu), state.PlaytimeSeconds,
                    (long)Math.Max(0, played));
            }

            PortStore.SaveState(_settings, effort.Id, state);

            if (_settings.AutoSaveBackups && _settings.AutoSaveAfter)
            {
                try
                {
                    var backup = SaveManager.Backup(_settings, effort.Id, recipe, "after play", _settings.AutoSaveKeep);
                    if (backup is not null)
                        AppendLog("Save backup kept after play: " + backup.SizeText + ".");
                }
                catch (Exception ex)
                {
                    AppendLog("Could not back up the saves: " + ex.Message);
                }
            }

            // The report is written after the playtime, so it can be shown with the port's card.
            var recorder = _session;
            _session = null;
            if (recorder is not null)
            {
                try
                {
                    var finished = recorder.Finish(attempt?.ExitCode ?? -1);
                    if (_settings.SessionReports && (finished.HasFrames || finished.Seconds >= 60))
                        AppendLog("Session kept: " + finished.Summary
                                  + (finished.HasFrames ? $" · 1% low {finished.Low1Fps:0.#} fps" : ""));
                    if (_settings.SessionReports && SessionsPage.Visibility == Visibility.Visible)
                        RefreshSessions();
                }
                catch (Exception ex)
                {
                    AppendLog("Could not keep the session: " + ex.Message);
                }
                finally
                {
                    recorder.Dispose();
                }
            }

            if (ReferenceEquals(_effort, effort))
            {
                _state = state;
                _row?.Update(state, effort);
                UpdateActions();
                RefreshLogBox();
                BuildDetail();
            }
            if (string.Equals(_playRow?.Effort.Id, effort.Id, StringComparison.OrdinalIgnoreCase))
                RefreshPlay();

            MaybeAskForStar(DateTime.UtcNow - startedAt);
            MaybeAskForReview(effort, state, DateTime.UtcNow - startedAt);
        }
    }

    private sealed record LaunchAttempt(int ExitCode, TimeSpan Elapsed, string? Window, string Output);

    private async Task<LaunchAttempt> RunOnceAsync(string exe, string work, string args, Dictionary<string, string> env)
    {
        var mark = _log.Length;
        var started = DateTime.UtcNow;
        string? window = null;
        AppendLog("> " + exe + (args.Length > 0 ? " " + args : ""));

        var code = await Task.Run(() => Runner.RunAsync(exe, work, args, env,
            line => Dispatcher.BeginInvoke(new Action(() =>
            {
                AppendLog(line);
                _console?.Append(line);
                _session?.Line(line);
            })),
            _runCts!.Token,
            proc =>
            {
                _currentProcess = proc;
                _session?.Attach(proc);
                _ = WatchWindowAsync(proc, title => window = title);
            },
            _recipe?.Run.Stdin));

        var output = _log.Length > mark ? _log.ToString(mark, _log.Length - mark) : "";
        return new LaunchAttempt(code, DateTime.UtcNow - started, window, output);
    }

    private async Task WatchWindowAsync(System.Diagnostics.Process process, Action<string> onWindow)
    {
        var warnedAboutInput = false;

        for (var i = 0; i < 300; i++)
        {
            await Task.Delay(1000);
            if (process.HasExited) return;

            string title;
            try { title = process.MainWindowTitle; } catch { return; }
            if (!string.IsNullOrWhiteSpace(title))
            {
                onWindow(title);
                await Dispatcher.InvokeAsync(() =>
                {
                    AppendLog("Game window: " + title);
                    SetLaunchStatus("Running · " + title);
                });
                return;
            }

            // No window after half a minute, and the last output looks like a question: say so.
            if (!warnedAboutInput && i >= 30)
            {
                warnedAboutInput = true;
                var tail = _log.Length > 600 ? _log.ToString(_log.Length - 600, 600) : _log.ToString();
                var asks = System.Text.RegularExpressions.Regex.IsMatch(tail,
                    @"\[[Yy]/[Nn]\]|\([yYnN]/[yYnN]\)|press any key|continue\?",
                    System.Text.RegularExpressions.RegexOptions.IgnoreCase);

                if (asks)
                {
                    await Dispatcher.InvokeAsync(() =>
                    {
                        AppendLog("This build is asking a question. The launcher already closed its input, so it is using the default answer.");
                        AppendLog("If it stays here, add a \"stdin\" answer to the recipe for this port.");
                        AppendLog("Log: " + Path.Combine(PathService.LogsDir(_settings, _effort?.Id ?? "port"),
                            "latest launch file in this folder"));
                    });
                }
            }
        }
    }

    private string? FindPortExecutable(Effort effort)
    {
        var port = PathService.PortDir(_settings, effort.Id);
        if (!Directory.Exists(port)) return null;

        var noise = new[] { "unins", "vcredist", "vc_redist", "unitycrash", "crashreport", "dxsetup", "dotnet" };

        return Directory.EnumerateFiles(port, "*.exe", SearchOption.AllDirectories)
            .Where(f => !noise.Any(n => Path.GetFileName(f).Contains(n, StringComparison.OrdinalIgnoreCase)))
            .Select(f => new FileInfo(f))
            .OrderByDescending(f => Guess(f.Name))
            .ThenByDescending(f => f.Length)
            .FirstOrDefault()?.FullName;

        static int Guess(string name)
        {
            var n = name.ToLowerInvariant();
            var score = 0;
            if (n.Contains("engine")) score += 4;
            if (n.Contains("play")) score += 3;
            if (n.Contains("victory") || n.Contains("kelvar") || n.Contains("dexnom")) score += 2;
            if (n is "kelvaroq.exe" or "setup.exe") score -= 3;
            return score;
        }
    }

    private (string Exe, string Args)? FindEngineFallback(Effort effort, string log, string currentExe)
    {
        var rejected = log.Contains("unrecognized subcommand", StringComparison.OrdinalIgnoreCase)
                       || log.Contains("Usage:", StringComparison.OrdinalIgnoreCase)
                       || log.Contains("unknown command", StringComparison.OrdinalIgnoreCase);
        if (!rejected) return null;

        var gameExe = InstallEngine.FindGameExe(PathService.GameDir(_settings, effort.Id));
        if (gameExe is null) return null;

        var app = PathService.AppDir(_settings, effort.Id);
        if (Directory.Exists(app))
        {
            var engine = Directory.EnumerateFiles(app, "*engine*.exe", SearchOption.AllDirectories)
                .FirstOrDefault(f => !Path.GetFileName(f).Contains("desktop", StringComparison.OrdinalIgnoreCase));
            if (engine is not null) return (engine, $"run \"{gameExe}\" --execute");
        }

        // No separate engine: this binary is the engine, it just has no play subcommand.
        return (currentExe, $"run \"{gameExe}\" --execute");
    }

    private void ExplainFailure(string text)
    {
        if (text.Contains("VCRUNTIME140", StringComparison.OrdinalIgnoreCase) ||
            text.Contains("MSVCP140", StringComparison.OrdinalIgnoreCase) ||
            text.Contains("0xc000007b", StringComparison.OrdinalIgnoreCase))
            AppendLog("Fix: install the Microsoft Visual C++ x64 redistributable, then launch again: https://aka.ms/vs/17/release/vc_redist.x64.exe");

        if (text.Contains("not on PATH", StringComparison.OrdinalIgnoreCase) ||
            (text.Contains("cargo", StringComparison.OrdinalIgnoreCase) && text.Contains("not found", StringComparison.OrdinalIgnoreCase)))
            AppendLog("Fix: install Rust from rustup.rs with the MSVC toolchain, then press Retry install.");

        if (text.Contains("no such file", StringComparison.OrdinalIgnoreCase) &&
            text.Contains("game_scarlett_master", StringComparison.OrdinalIgnoreCase))
            AppendLog("Fix: the folder in Settings does not hold the game executable. Point it at the folder that does.");

        if (text.Contains("storage", StringComparison.OrdinalIgnoreCase) &&
            text.Contains("denied", StringComparison.OrdinalIgnoreCase))
            AppendLog("Fix: a port could not write its cache. Check that " + PathService.LocalRoot + " is writable.");
    }

    /// <summary>A crash inside the port: say so plainly and do not point the user at our tracker.</summary>
    private void ShowPortFailure(Effort effort, LaunchAttempt attempt, FailureInfo failure)    {
        // A missing DLL is nearly always the Visual C++ runtime, and that one the launcher can fix
        // itself: ask to install it, or copy it beside the port when the user says no.
        if (failure.NeedsVcRuntime) OfferVcRuntime(effort);

        var code = unchecked((uint)attempt.ExitCode);
        var history = FailureHistory.Note(attempt.ExitCode, attempt.Output);
        var body =
            $"Launch failed for {effort.Name} ({effort.Repo}).\n" +
            $"Exit code {attempt.ExitCode} (0x{code:X8}) — {failure.Reason}.\n" +
            $"Ran for {attempt.Elapsed.TotalSeconds:0} seconds.\n\n" +
            failure.Explanation + "\n\n" +
            failure.Advice + "\n\n" +
            (history is null ? "" : history + "\n\n") +
            "Last output, colour codes removed:\n" +
            FailureClassifier.Tail(attempt.Output) + "\n";

        try
        {
            var fixes = new List<FixAction>();
            if (failure.NeedsVcRuntime)
                fixes.Add(new("Install VC++ runtime", () => OfferVcRuntime(effort), true));
            fixes.Add(new("Try again", () => _ = LaunchAsync(), !failure.NeedsVcRuntime));
            fixes.Add(new("Open port folder", () => OpenPortFolder(effort)));
            fixes.Add(new("Open latest log", () => OpenLatestPortLog(effort)));

            new ErrorReportWindow(
                $"Launch failed for {effort.Name}",
                body,
                failure.Explanation + " " + failure.Advice,
                offerIssue: false,
                externalUrl: string.IsNullOrWhiteSpace(effort.Repo) ? null : RepoWeb(effort.Repo),
                header: failure.Kind == FailureKind.Port
                    ? "This is the port, not the launcher"
                    : "A dependency is missing, not a launcher bug",
                saveDiagnostics: text => SaveFailureDiagnostics(effort, text),
                // Filing it here is still allowed, so the form arrives with the code and log filled in
                // instead of "No response" for both.
                portReportUrl: ErrorReporter.PortCrashUrl(effort, attempt.ExitCode, attempt.Output, _settings, _rig),
                fixes: fixes)
            {
                Owner = this
            }.ShowDialog();
        }
        catch (Exception ex)
        {
            StatusText.Text = failure.Reason + ".";
            AppendLog("Could not show the failure details: " + ex.Message);
        }
    }

    /// <summary>
    /// Asks once: install the Visual C++ runtime with Windows' permission prompt, or copy the
    /// runtime the launcher already carries beside the port, which needs no permission.
    /// </summary>
    private void OfferVcRuntime(Effort effort)
    {
        var answer = Dialog.YesNoCancel(this, "Visual C++ runtime needed",
            "This port needs the Microsoft Visual C++ x64 runtime.\n\n" +
            "Install it now: Windows will ask for administrator permission.\n" +
            "Copy beside the port: no permission needed.\n" +
            "Cancel: do nothing.",
            yes: "Install it", no: "Copy beside the port", cancel: "Cancel");

        if (answer is null or "cancel") return;

        if (answer == "yes")
        {
            _ = InstallVcRuntimeAsync();
            return;
        }

        // A port that has never launched has no exe in its state yet, so fall back through its
        // working folder to the game folder the installer linked.
        var folder = VcRuntime.TargetFolder(_settings, effort.Id, _state);
        if (folder is null)
        {
            var expected = PathService.PortDir(_settings, effort.Id);
            Dialog.Info(this, "Port folder not found",
                "The port's folder was not found, so the runtime could not be copied.\n\n" +
                "Looked for " + expected + ".\nIf the port is not installed yet, install it first.");
            return;
        }

        var copied = VcRuntime.DeployLocal(folder);
        AppendLog(copied.Count > 0
            ? "Visual C++ runtime copied into " + folder + ": " + string.Join(", ", copied)
            : "No runtime files were available to copy.");

        Dialog.Info(this, "Visual C++ runtime",
            copied.Count > 0
                ? $"Copied {Count(copied.Count, "runtime file")} into:\n{folder}\n\nLaunch it again."
                : "The launcher has no runtime files to copy here, so it has to be installed instead.");
    }

    private async Task InstallVcRuntimeAsync()
    {
        try
        {
            var (ok, message) = await VcRuntime.InstallAsync(
                line => Dispatcher.BeginInvoke(new Action(() => AppendLog(line))), CancellationToken.None);

            Dialog.Info(this, "Visual C++ runtime", message);
        }
        catch (Exception ex)
        {
            Dialog.Info(this, "Could not install the runtime", ex.Message);
        }
    }

    /// <summary>Best effort malware check of the files that were just installed.</summary>
    private void ScanInstalledFiles(PortState state, Effort effort)
    {
        var files = RunnerFiles(state, effort);
        if (files.Count == 0) return;

        _ = Task.Run(() =>
        {
            string? infected = null;

            for (var i = 0; i < files.Count; i++)
            {
                var index = i;
                Dispatcher.BeginInvoke(new Action(() =>
                {
                    if (_busy || _effort?.Id != effort.Id || _bar is null || _phaseText is null) return;

                    var name = Path.GetFileName(files[index]);
                    StatusText.Text = $"Checking for malware… {index + 1} of {files.Count} · {name}";
                    _bar.Visibility = Visibility.Visible;
                    _bar.IsIndeterminate = true;
                    _phaseText.Text = $"Checking for malware… {index + 1} of {files.Count}";
                    _phaseText.Visibility = Visibility.Visible;
                }));

                var (result, text) = Checksums.DefenderScan(files[index], CancellationToken.None);
                if (result == ScanResult.Infected) infected = Path.GetFileName(files[index]);

                Dispatcher.BeginInvoke(new Action(() =>
                {
                    AppendLog("Security check: " + Path.GetFileName(files[index]) + " — " + text);

                    if (result != ScanResult.Infected) return;

                    Dialog.Info(this, "Windows Defender found a threat",
                        "Windows Defender reports a threat in " + Path.GetFileName(files[index]) +
                        ".\n\nDo not run it. Uninstall the port and download it again from its own repository.");
                }));
            }

            Dispatcher.BeginInvoke(new Action(() =>
            {
                StatusText.Text = "Malware check finished for " + Count(files.Count, "file") + ".";

                if (_effort?.Id == effort.Id && _securityText is not null)
                {
                    _securityText.Text = infected is null
                        ? $"Clean · {files.Count} file(s) · {DateTime.Now:HH:mm}"
                        : "Threat found in " + infected;
                    _securityText.Foreground = Brush(infected is null ? "MutedBrush" : "DangerBrush");
                }

                // Another port may have been selected meanwhile; leave its card alone.
                if (_busy || _effort?.Id != effort.Id || _bar is null || _phaseText is null) return;
                if (!_phaseText.Text.StartsWith("Checking for malware", StringComparison.OrdinalIgnoreCase)) return;

                _bar.Visibility = Visibility.Collapsed;
                _phaseText.Visibility = Visibility.Collapsed;
            }));
        });
    }

    /// <summary>The port's own programs: its launch exe, binaries beside it, and any file the
    /// installer placed into the game folder.</summary>
    private List<string> RunnerFiles(PortState state, Effort effort)
    {
        var files = new List<string>();

        void Add(string? path)
        {
            if (string.IsNullOrWhiteSpace(path)) return;
            try
            {
                if (File.Exists(path) && !files.Contains(path, StringComparer.OrdinalIgnoreCase))
                    files.Add(path);
            }
            catch { }
        }

        Add(state.Exe);

        var app = PathService.AppDir(_settings, effort.Id);
        if (Directory.Exists(app))
            foreach (var file in Directory.EnumerateFiles(app, "*", SearchOption.TopDirectoryOnly))
                if (IsBinary(file)) Add(file);

        var port = PathService.PortDir(_settings, effort.Id);
        if (Directory.Exists(port))
            foreach (var file in Directory.EnumerateFiles(port, "*", SearchOption.TopDirectoryOnly))
                if (IsBinary(file)) Add(file);

        var game = PathService.GameDir(_settings, effort.Id);
        var asset = _recipe?.Source.Asset ?? "";
        if (Directory.Exists(game) && asset.Length > 0 && asset != "*")
            foreach (var file in Directory.EnumerateFiles(game, "*", SearchOption.TopDirectoryOnly))
                if (IsBinary(file) && Hardlinker.GlobMatch(Path.GetFileName(file), asset)) Add(file);

        return files.Take(12).ToList();
    }

    private static bool IsBinary(string path) =>
        path.EndsWith(".exe", StringComparison.OrdinalIgnoreCase) ||
        path.EndsWith(".dll", StringComparison.OrdinalIgnoreCase) ||
        path.EndsWith(".asi", StringComparison.OrdinalIgnoreCase) ||
        path.EndsWith(".bat", StringComparison.OrdinalIgnoreCase) ||
        path.EndsWith(".cmd", StringComparison.OrdinalIgnoreCase) ||
        path.EndsWith(".ps1", StringComparison.OrdinalIgnoreCase);

    /// <summary>A failed install that is not the launcher's fault: no issue report.</summary>
    private void ShowInstallFailure(Effort effort, string message, FailureInfo failure)
    {
        var body =
            $"Install failed for {effort.Name} ({effort.Repo}).\n\n" +
            failure.Reason + ".\n\n" + failure.Explanation + "\n\n" + failure.Advice + "\n\n" +
            "Error:\n" + FailureClassifier.Strip(message);

        try
        {
            new ErrorReportWindow(
                $"Install failed for {effort.Name}",
                body,
                failure.Explanation + " " + failure.Advice,
                offerIssue: false,
                externalUrl: string.IsNullOrWhiteSpace(effort.Repo) ? null : RepoWeb(effort.Repo),
                header: failure.Kind == FailureKind.Port
                    ? "This is the project, not the launcher"
                    : "This is the machine or the network, not the launcher",
                saveDiagnostics: text => SaveFailureDiagnostics(effort, text),
                fixes: new FixAction[]
                {
                    new("Retry install", () => _ = InstallAsync(), true),
                    new("Open port folder", () => OpenPortFolder(effort)),
                    new("Open latest log", () => OpenLatestPortLog(effort)),
                    new("Check tools", () => ShowSettingsPage())
                })
            {
                Owner = this
            }.ShowDialog();
        }
        catch (Exception ex)
        {
            AppendLog("Could not show the failure details: " + ex.Message);
        }
    }

    private void OpenPortFolder(Effort effort)
    {
        var dir = PathService.PortDir(_settings, effort.Id);
        Directory.CreateDirectory(dir);
        Process.Start(new ProcessStartInfo(dir) { UseShellExecute = true });
    }

    private void OpenLatestPortLog(Effort effort)
    {
        var dir = PathService.LogsDir(_settings, effort.Id);
        Directory.CreateDirectory(dir);
        var file = Directory.EnumerateFiles(dir).OrderByDescending(File.GetLastWriteTimeUtc).FirstOrDefault();
        if (file is null)
        {
            StatusText.Text = "No log yet for this port.";
            return;
        }
        Process.Start(new ProcessStartInfo(file) { UseShellExecute = true });
    }

    /// <summary>Zips the report, the launcher log and the port's logs into the output folder.</summary>
    private string? SaveFailureDiagnostics(Effort effort, string body)
    {
        try
        {
            var dir = Path.Combine(PortTools.OutputRoot(_settings), "diagnostics");
            Directory.CreateDirectory(dir);
            var zip = Path.Combine(dir, $"{effort.Id}-{DateTime.Now:yyyyMMdd-HHmmss}.zip");

            var temp = Path.Combine(Path.GetTempPath(), "vl-diagnostics-" + Guid.NewGuid().ToString("N"));
            Directory.CreateDirectory(temp);

            try
            {
                File.WriteAllText(Path.Combine(temp, "report.txt"),
                    ErrorReporter.Sanitize(body, effort, _settings));

                var log = Directory.EnumerateFiles(DebugLog.Folder, "debug-*.log")
                    .OrderByDescending(File.GetLastWriteTimeUtc)
                    .FirstOrDefault();
                if (log is not null)
                    File.WriteAllText(Path.Combine(temp, "launcher.log"),
                        ErrorReporter.Sanitize(File.ReadAllText(log), effort, _settings));

                var portLogs = PathService.LogsDir(_settings, effort.Id);
                if (Directory.Exists(portLogs))
                    foreach (var file in Directory.EnumerateFiles(portLogs)
                                 .OrderByDescending(File.GetLastWriteTimeUtc).Take(4))
                        File.WriteAllText(Path.Combine(temp, "port-" + Path.GetFileName(file)),
                            ErrorReporter.Sanitize(File.ReadAllText(file), effort, _settings));

                var state = Path.Combine(PathService.PortDir(_settings, effort.Id), "state.json");
                if (File.Exists(state))
                    File.WriteAllText(Path.Combine(temp, "state.json"),
                        ErrorReporter.Sanitize(File.ReadAllText(state), effort, _settings));

                if (File.Exists(zip)) File.Delete(zip);
                System.IO.Compression.ZipFile.CreateFromDirectory(temp, zip);
            }
            finally
            {
                try { Directory.Delete(temp, true); } catch { }
            }

            return zip;
        }
        catch
        {
            return null;
        }
    }

    private void OfferIssue(string stage, Effort effort, string error)
    {
        try
        {
            var title = ErrorReporter.Title(stage, effort.Name);
            var body = ErrorReporter.Body(stage, effort, error, LogTail(40), _settings, _rig);
            var dialog = new ErrorReportWindow(
                title,
                body,
                $"{stage} for {effort.Name}. A prefilled report is ready — nothing is sent until you submit it on GitHub.",
                saveDiagnostics: text => SaveFailureDiagnostics(effort, text))
            {
                Owner = this
            };
            dialog.ShowDialog();

                BuildDetail();
        }
        catch (Exception ex)
        {
            StatusText.Text = "Could not prepare the report: " + ex.Message;
        }
    }

    private string LogTail(int lines)
    {
        var all = _log.ToString().Split('\n');
        return string.Join("\n", all.Skip(Math.Max(0, all.Length - lines))).TrimEnd();
    }

    private void SaveLaunchLog(Effort effort)
    {
        try
        {
            var dir = PathService.LogsDir(_settings, effort.Id);
            Directory.CreateDirectory(dir);
            var path = Path.Combine(dir, $"launch-{DateTime.Now:yyyyMMdd-HHmmss}.log");
            File.WriteAllText(path, _log.ToString());
            AppendLog("Log saved: " + path);
        }
        catch
        {
            // a log that cannot be written is not worth failing the launch for
        }
    }

    private void SetLaunchStatus(string text)
    {
        if (!ReferenceEquals(_effort, _launchOwner)) return;
        StatusText.Text = text;
        if (_phaseText is not null)
        {
            _phaseText.Text = text;
            _phaseText.Foreground = Brush("MutedBrush");
        }
        if (_bar is not null)
        {
            _bar.Visibility = Visibility.Collapsed;
            _bar.IsIndeterminate = false;
        }
    }
    /// <summary>A native Linux build listed on Windows: it cannot be installed, run or updated here.</summary>
    private static bool LinuxOnlyHere(Effort effort) =>
        OperatingSystem.IsWindows()
        && string.Equals(effort.Platform, "linux", StringComparison.OrdinalIgnoreCase);

    private void UpdateActions()
    {
        if (_primary is null) return;
        UpdateNoModsButton();

        var thisUninstalling = _uninstallingId is not null
            && string.Equals(_uninstallingId, _effort?.Id, StringComparison.OrdinalIgnoreCase);
        var thisPortBusy = _busy && string.Equals(_installingId, _effort?.Id, StringComparison.Ordinal);

        _primary.IsEnabled = true;
        _cancel!.Visibility = thisPortBusy && !thisUninstalling ? Visibility.Visible : Visibility.Collapsed;

        if (_uninstall is not null && _effort is not null)
        {
            _uninstall.Visibility = PortStore.PortExists(_settings, _effort.Id) ? Visibility.Visible : Visibility.Collapsed;
            _uninstall.IsEnabled = !_busy && !_running;
        }
        // A mod's page belongs to a port that is here: nothing can be installed into a missing one.
        if (_modsBtn is not null && _effort is not null)
            _modsBtn.Visibility = PortStore.PortExists(_settings, _effort.Id) ? Visibility.Visible : Visibility.Collapsed;

        if (thisUninstalling)
        {
            _primary.Content = "Uninstalling…";
            _primary.IsEnabled = false;
            return;
        }

        if (thisPortBusy)
        {
            _primary.Content = "Working…";
            _primary.IsEnabled = false;
            return;
        }

        if (_busy)
        {
            _primary.Content = _uninstallingId is not null ? "Removing…" : "Installing…";
            _primary.IsEnabled = false;
            return;
        }

        // A private build has nothing to download: no Install, no Launch, and the notice says why.
        if (_effort is { Private: true })
        {
            _primary.Content = "Private build";
            _primary.IsEnabled = false;
            _primary.ToolTip = "The author has not published this build, or GitHub has blocked it. " +
                               "There is nothing to download and nothing to launch.";
            return;
        }

        // A native Linux build cannot be installed or run here at all, even when a partial folder
        // from an earlier version exists: say so instead of offering Launch, Retry or Update.
        if (_effort is not null && LinuxOnlyHere(_effort))
        {
            _primary.Content = "Linux only";
            _primary.IsEnabled = false;
            _primary.ToolTip = "This is a native Linux build; install it on a Linux machine.";
            return;
        }

        if (_running)
        {
            _primary.Content = "Stop";
            return;
        }

        // A different release is picked in the version card: Launch becomes Update, and pressing it
        // installs that release instead of starting the one already there.
        var pin = _effort is null ? "" : PinnedTag(_effort.Id);
        if (_effort is not null && pin.Length > 0
            && !string.Equals(pin, _state.InstalledRef ?? "", StringComparison.OrdinalIgnoreCase)
            && PortStore.PortExists(_settings, _effort.Id))
        {
            _primary.Content = "Update";
            _primary.ToolTip = "Install " + pin;
            return;
        }

        if (_state.CanLaunch)
        {
            var mods = _effort is null ? 0 : ModInstaller.CountForPort(_effort.Id);
            _primary.Content = "Launch" + (mods > 0 ? $" ({mods} mod{(mods == 1 ? "" : "s")})" : "");
            _primary.ToolTip = null;
            return;
        }

        if (_state.IsReady)
        {
            // A release can move its exe; launching re-resolves it instead of stranding the port.
            var mods = _effort is null ? 0 : ModInstaller.CountForPort(_effort.Id);
            _primary.Content = "Launch" + (mods > 0 ? $" ({mods} mod{(mods == 1 ? "" : "s")})" : "");
            _primary.ToolTip = null;
            return;
        }

        if (_effort is not null && !PortStore.PortExists(_settings, _effort.Id)
            && (_recipe is null
                || string.Equals(_recipe.Source.Type, "manual", StringComparison.OrdinalIgnoreCase)
                || !RecipeStore.HasRecipe(_effort.Id)))
        {
            var hasRepo = !string.IsNullOrWhiteSpace(_effort.Repo) ||
                          !string.IsNullOrWhiteSpace(_recipe?.Homepage);
            if (!hasRepo)
            {
                _primary.Content = "Not supported yet";
                _primary.IsEnabled = false;
                _primary.ToolTip = "PortWatch lists this build, but it has no public repository or install recipe yet.";
                return;
            }

            _primary.Content = "Open repository";
            _primary.IsEnabled = true;
            _primary.ToolTip = "This port has no automatic install: build it with the project's own steps.";
            return;
        }

        if (_effort is not null && _effort.RepoGone && !PortStore.PortExists(_settings, _effort.Id))
        {
            _primary.Content = "NUKED";
            _primary.IsEnabled = false;
            _primary.ToolTip = "The repository is gone. Change the repository link in Tools, or wait for an update.";
            return;
        }

        if (string.IsNullOrWhiteSpace(_settings.GameFolder))
        {
            _primary.Content = "Install";
            _primary.IsEnabled = false;
            return;
        }

        _primary.Content = _state.Phase is "Failed" or "Cancelled"
            ? "Retry install"
            : _effort is not null && RecipeStore.HasRecipe(_effort.Id) ? "Install" : "Install anyway";
    }

    /// <summary>The installing port's row shows its own bar, so selecting another port does not hide
    /// work that is still running. A null progress clears it.</summary>
    private void ShowRowProgress(string id, InstallProgress? p)
    {
        _installProgress = p;
        _installActive = p is not null && p.Phase is not (Phase.Ready or Phase.Failed or Phase.Cancelled);

        var row = _rows.FirstOrDefault(r => string.Equals(r.Effort.Id, id, StringComparison.OrdinalIgnoreCase));
        if (row is null) return;
        row.SetInstallProgress(_installActive, p?.Percent ?? 0, _installActive && p?.Percent is null,
                               p?.Detail ?? "");
    }

    private void UpdateProgress(InstallProgress? p)
    {
        if (_bar is null || _phaseText is null) return;

        // A rebuild must not blank the warm-up bar while the warm-up is still running.
        if (_shaderPrepRunning) return;

        if (p is null)
        {
            if (_state.Phase is "Failed" or "Cancelled")
            {
                _bar.Visibility = Visibility.Collapsed;
                _bar.IsIndeterminate = false;
                _phaseText!.Text = _state.LastError ?? "";
                _phaseText.Visibility = Visibility.Visible;
                _phaseText.Foreground = Brush("DangerBrush");
            }
            else if (_state.IsReady)
            {
                _bar.Visibility = Visibility.Collapsed;
                _phaseText!.Text = "";
                _phaseText.Visibility = Visibility.Collapsed;
            }
            else
            {
                _bar.Visibility = Visibility.Collapsed;
                _phaseText!.Text = "";
                _phaseText.Visibility = Visibility.Collapsed;
            }
            return;
        }

        _bar.Visibility = Visibility.Visible;
        _bar.IsIndeterminate = p.Percent is null && p.Phase is not (Phase.Failed or Phase.Cancelled);
        _bar.Value = p.Percent ?? 0;
        _phaseText!.Text = p.Detail;
        _phaseText.Visibility = Visibility.Visible;
        _phaseText.Foreground = p.Phase is Phase.Failed or Phase.Cancelled ? Brush("DangerBrush") : Brush("MutedBrush");
    }

    // ---------------------------------------------------------------- app-wide tasks

    private sealed class ActivityRowUi
    {
        public Border Root = null!;
        public TextBlock Title = null!;
        public TextBlock Detail = null!;
        public TextBlock Percent = null!;
    }

    private void ActivityToggle_Click(object sender, RoutedEventArgs e)
    {
        _activityExpanded = !_activityExpanded;
        RenderActivity();
    }

    private void OnActivityChanged()
    {
        if (Dispatcher.HasShutdownStarted || Dispatcher.HasShutdownFinished) return;
        if (!Dispatcher.CheckAccess())
        {
            try { Dispatcher.BeginInvoke(new Action(OnActivityChanged)); } catch { }
            return;
        }
        if (_activityRenderQueued) return;
        _activityRenderQueued = true;
        try
        {
            Dispatcher.BeginInvoke(System.Windows.Threading.DispatcherPriority.Background,
                new Action(() => { _activityRenderQueued = false; RenderActivity(); }));
        }
        catch
        {
            _activityRenderQueued = false;
        }
    }

    private void RenderActivity()
    {
        if (ActivityPanel is null) return;
        IReadOnlyList<ActivityItem> items;
        try { items = ActivityCenter.Shared.Snapshot(); }
        catch { return; }

        var active = items.Where(i => i.State == ActivityState.Running).ToList();
        var visible = items.OrderBy(i => i.StartedAt).ToList();
        if (visible.Count == 0)
        {
            ActivityPanel.Visibility = Visibility.Collapsed;
            ActivityScroll.Visibility = Visibility.Collapsed;
            _activityExpanded = false;
            ActivityRows.Children.Clear();
            _activityUi.Clear();
            _activityTimer.Stop();
            return;
        }

        ActivityPanel.Visibility = Visibility.Visible;
        ActivityHeader.Visibility = Visibility.Visible;
        ActivityToggleButton.Content = _activityExpanded ? "Collapse" : "Expand";
        ActivityScroll.Visibility = _activityExpanded ? Visibility.Visible : Visibility.Collapsed;
        var keep = new HashSet<int>(visible.Select(i => i.Id));
        foreach (var id in _activityUi.Keys.Where(k => !keep.Contains(k)).ToList())
        {
            ActivityRows.Children.Remove(_activityUi[id].Root);
            _activityUi.Remove(id);
        }

        foreach (var item in visible)
        {
            if (!_activityUi.TryGetValue(item.Id, out var row))
            {
                row = BuildActivityRow(item);
                _activityUi[item.Id] = row;
                ActivityRows.Children.Add(row.Root);
            }
            UpdateActivityRow(row, item);
        }

        if (active.Count > 0)
        {
            if (active.Count == 1)
            {
                var only = active[0];
                ActivitySummary.Text = ActivityCenter.Summary(1, only.Title);
                ActivityPercent.Text = ActivityCenter.Progress(only);
                if (only.Percent is null)
                {
                    ActivityOverallBar.IsIndeterminate = true;
                    ActivityOverallBar.Value = 0;
                }
                else
                {
                    ActivityOverallBar.IsIndeterminate = false;
                    ActivityOverallBar.Value = Math.Clamp(only.Percent.Value, 0, 100);
                }
            }
            else
            {
                ActivitySummary.Text = ActivityCenter.Summary(active.Count);
                if (active.Any(t => t.Percent is null))
                {
                    ActivityOverallBar.IsIndeterminate = true;
                    ActivityOverallBar.Value = 0;
                    ActivityPercent.Text = "Working…";
                }
                else
                {
                    var avg = active.Average(t => t.Percent ?? 0);
                    ActivityOverallBar.IsIndeterminate = false;
                    ActivityOverallBar.Value = Math.Clamp(avg, 0, 100);
                    ActivityPercent.Text = $"{avg:0}%";
                }
            }
        }
        else
        {
            var last = visible[^1];
            var prefix = last.State switch
            {
                ActivityState.Done => "Done: ",
                ActivityState.Cancelled => "Cancelled: ",
                _ => "Failed: "
            };
            ActivitySummary.Text = (prefix + last.Title).ToUpperInvariant();
            ActivityPercent.Text = "";
        }
        ActivityOverallBar.Visibility = active.Count > 0 ? Visibility.Visible : Visibility.Collapsed;

        if (items.Any(i => i.State != ActivityState.Running) && !_activityTimer.IsEnabled)
            _activityTimer.Start();
        else if (active.Count > 0 && items.All(i => i.State == ActivityState.Running))
            _activityTimer.Stop();
    }

    private static ActivityRowUi BuildActivityRow(ActivityItem item)
    {
        var root = new Border
        {
            BorderBrush = (Brush)Application.Current.FindResource("LineBrush"),
            BorderThickness = new Thickness(0, 1, 0, 0),
            Padding = new Thickness(0, 5, 0, 3)
        };
        var stack = new StackPanel();
        var head = new DockPanel { Margin = new Thickness(0, 0, 0, 2) };
        var title = new TextBlock
        {
            Text = item.Title,
            FontSize = 12,
            FontWeight = FontWeights.SemiBold,
            Foreground = (Brush)Application.Current.FindResource("TextBrush"),
            TextTrimming = TextTrimming.CharacterEllipsis,
            VerticalAlignment = VerticalAlignment.Center
        };
        var percent = new TextBlock
        {
            Style = (Style)Application.Current.FindResource("Mono"),
            FontSize = 11,
            Foreground = (Brush)Application.Current.FindResource("MutedBrush"),
            VerticalAlignment = VerticalAlignment.Center,
            Margin = new Thickness(8, 0, 0, 0)
        };
        DockPanel.SetDock(percent, Dock.Right);
        head.Children.Add(percent);
        head.Children.Add(title);
        stack.Children.Add(head);
        var detail = new TextBlock
        {
            Style = (Style)Application.Current.FindResource("Meta"),
            FontSize = 11,
            TextTrimming = TextTrimming.CharacterEllipsis,
            Margin = new Thickness(0, 0, 0, 3)
        };
        stack.Children.Add(detail);
        root.Child = stack;
        return new ActivityRowUi { Root = root, Title = title, Detail = detail, Percent = percent };
    }

    private static void UpdateActivityRow(ActivityRowUi row, ActivityItem item)
    {
        row.Title.Text = item.Title;
        row.Detail.Text = item.Detail;
        row.Detail.Foreground = (Brush)Application.Current.FindResource(
            item.State == ActivityState.Failed ? "DangerBrush" : "MutedBrush");
        row.Percent.Text = item.State switch
        {
            ActivityState.Done => "Done",
            ActivityState.Failed => "Failed",
            ActivityState.Cancelled => "Cancelled",
            _ => item.Percent is null ? "Working…" : $"{item.Percent:0}%"
        };
    }

    // ---------------------------------------------------------------- settings

    private void Suggest_Click(object sender, RoutedEventArgs e)
    {
        try
        {
            new SuggestionWindow { Owner = this }.ShowDialog();
        }
        catch (Exception ex)
        {
            StatusText.Text = "Could not open the suggestion window: " + ex.Message;
        }
    }

    private void Settings_Click(object sender, RoutedEventArgs e) => SelectTab("settings");

    private async void ApplyGameFolder(string folder)
    {
        if (string.IsNullOrWhiteSpace(folder)) return;
        if (!Directory.Exists(folder))
        {
            StatusText.Text = "That folder does not exist.";
            return;
        }

        if (IsDriveRoot(folder))
        {
            Dialog.Info(this, "Pick the game folder",
                "The folder has to hold the game files, not be the drive itself - the workspace would end up inside it.");
            return;
        }

        folder = Path.GetFullPath(folder).TrimEnd('\\');
        _settings.GameFolder = folder;
        _settings.WorkspaceRoot = null;
        PortStore.SaveSettings(_settings);

        StatusText.Text = "Scanning " + folder + "…";
        _scan = await Task.Run(() => SystemInfo.Scan(folder));
        StatusText.Text = _scan.LooksLikeGame
            ? "Game folder: found " + _scan.Summary
            : "No GTA VI files found in that folder.";

        // Every stored state holds absolute paths from the old folder: an install no longer matches.
        foreach (var row in _rows)
        {
            var st = PortStore.LoadState(_settings, row.Effort.Id);
            var sameFolder = !string.IsNullOrWhiteSpace(st.GameRoot) &&
                             string.Equals(Path.GetFullPath(st.GameRoot!).TrimEnd('\\'), folder,
                                 StringComparison.OrdinalIgnoreCase);

            if (!sameFolder)
            {
                st.Phase = "NotInstalled";
                st.LastError = null;
                st.Exe = null;
                st.WorkDir = null;
                st.GameRoot = null;
                st.Snapshot.Clear();
                PortStore.SaveState(_settings, row.Effort.Id, st);
            }
            row.Update(st, row.Effort);
        }

        if (_effort is not null)
        {
            _state = PortStore.LoadState(_settings, _effort.Id);
            BuildDetail();
        }
    }

    private void ApplyPortsFolder(string folder)
    {
        if (string.IsNullOrWhiteSpace(folder) || !Directory.Exists(folder)) return;

        var gameRoot = Path.GetPathRoot(_settings.GameFolder ?? "");
        var portsRoot = Path.GetPathRoot(folder);
        if (!string.Equals(gameRoot, portsRoot, StringComparison.OrdinalIgnoreCase))
        {
            Dialog.Info(this, "Ports folder",
                "The ports folder has to be on the game's drive, because port files are hardlinked to it.");
            return;
        }

        if (!PathService.IsWorkspaceSafe(new Settings { GameFolder = _settings.GameFolder, WorkspaceRoot = folder }, out var unsafeReason))
        {
            Dialog.Info(this, "Ports folder", unsafeReason);
            return;
        }

        _settings.WorkspaceRoot = folder;
        PortStore.SaveSettings(_settings);
        StatusText.Text = "Ports folder set · " + folder;

        foreach (var row in _rows)
            row.Update(PortStore.LoadState(_settings, row.Effort.Id), row.Effort);

        if (_effort is not null)
        {
            _state = PortStore.LoadState(_settings, _effort.Id);
            if (_recipe is not null) RefreshStatePaths(_effort, _recipe, _state);
            BuildDetail();
        }

        _ = CheckPortUpdatesAsync();
    }

    private static bool IsDriveRoot(string folder) =>
        string.Equals(Path.GetFullPath(folder).TrimEnd('\\'),
                      (Path.GetPathRoot(Path.GetFullPath(folder)) ?? "").TrimEnd('\\'),
                      StringComparison.OrdinalIgnoreCase);

    // ---------------------------------------------------------------- chrome

    private void ApplyTheme(string preference)
    {
        var name = App.NormalizeTheme(preference);
        if (App.Current is App app) app.ApplyTheme(name);
        if (!string.Equals(_settings.Theme, name, StringComparison.Ordinal))
        {
            _settings.Theme = name;
            PortStore.SaveSettings(_settings);
        }
        ApplyFestive();
    }

    /// <summary>Show or hide every subtle seasonal ornament, and tint the selected-tab line.</summary>
    private void ApplyFestive()
    {
        _festiveSeason = FestiveOverlay.SeasonActive(DateTime.Now);
        _festive = _settings.ChristmasDecorations && _festiveSeason;
        if (FestiveLayer is not null)
        {
            FestiveLayer.Dark = App.DarkTheme;
            FestiveLayer.Active = _festive;
            FestiveLayer.Visibility = _festive ? Visibility.Visible : Visibility.Collapsed;
            FestiveLayer.InvalidateVisual();
        }
        if (TryFindResource(_festive ? "FestiveBrush" : "OutlineBrush") is Brush line)
            Resources["TabLineBrush"] = line;
        try
        {
            var mark = new BitmapImage(new Uri(_festive
                ? "pack://application:,,,/ViceLauncher;component/logo-christmas.png"
                : "pack://application:,,,/ViceLauncher;component/logo.png", UriKind.Absolute));
            if (HeaderLogo is not null) HeaderLogo.Source = mark;
            Icon = _festive
                ? new BitmapImage(new Uri("pack://application:,,,/ViceLauncher;component/logo-christmas.png", UriKind.Absolute))
                : _normalWindowIcon;
        }
        catch { /* an icon image must never stop the window opening */ }
        _settingsPage?.RefreshFestiveSeason();
    }

    /// <summary>Switch decorative motion off and snap any tab underlines; progress bars stop animating.</summary>
    private void ApplyMotion()
    {
        BarFill.ReducedMotion = _settings.ReduceMotion;
        if (FestiveLayer is not null) FestiveLayer.ReduceMotion = _settings.ReduceMotion;
        if (!_settings.ReduceMotion) return;
        foreach (var tab in TabButtons())
        {
            var target = tab.IsChecked == true ? 44.0 : 26.0;
            _tabBarWidths[tab] = target;
            if (tab.Template?.FindName("line", tab) is Border line)
            {
                var clip = EditableClip(line);
                clip.BeginAnimation(RectangleGeometry.RectProperty, null);
                clip.Rect = TabBarClipRect(target);
            }
            if (tab.Template?.FindName("hoverBg", tab) is Border bg)
            {
                bg.BeginAnimation(OpacityProperty, null);
                bg.Opacity = 0;
            }
        }
    }

    /// <summary>If January 2 (or November 15) passes while open, hide/show ornaments and their toggle.</summary>
    private void RefreshFestiveDay()
    {
        if (FestiveOverlay.SeasonActive(DateTime.Now) != _festiveSeason) ApplyFestive();
    }

    /// <summary>While "System" is chosen, the window follows the OS setting when it changes.</summary>
    private void FollowSystemTheme()
    {
        if (!string.Equals(_settings.Theme, "system", StringComparison.OrdinalIgnoreCase)) return;
        if (App.DarkTheme == App.SystemDark()) return;
        ApplyTheme("system");
        ApplyWindowTheme();
        if (_effort is not null) BuildDetail();
    }

    private void ApplyWindowTheme() => WindowChrome.Apply(this);

    /// <summary>Marks the port the board shows as running, so its row wears the turning outline.</summary>
    private void SetRowRunning(string id, bool running)
    {
        foreach (var row in _rows)
            if (string.Equals(row.Effort.Id, id, StringComparison.OrdinalIgnoreCase))
                row.SetRunning(running);

        // The board is told which port is open, so its "playing" count means something.
        if (!running)
        {
            BoardClient.SetPlaying(null, null, null);
            return;
        }

        foreach (var row in _rows)
        {
            if (!string.Equals(row.Effort.Id, id, StringComparison.OrdinalIgnoreCase)) continue;
            BoardClient.SetPlaying(row.Effort.Id, row.Effort.Name, string.Join("/", row.Effort.Gpu),
                PortStore.LoadState(_settings, row.Effort.Id).PlaytimeSeconds);
            break;
        }
    }

    /// <summary>"whiplash-amd" becomes "AMD"; an id without a known suffix keeps its own.</summary>
    private static string Suffix(string id)
    {
        var dash = id.LastIndexOf('-');
        var tail = dash >= 0 ? id[(dash + 1)..] : id;
        return tail.ToUpperInvariant() is "AMD" or "NVIDIA" ? tail.ToUpperInvariant() : tail;
    }

    /// <summary>One review window for the port on the card, tagged with the build it is installed at.</summary>
    private void OpenReview()
    {
        if (_effort is null) return;
        var state = PortStore.LoadState(_settings, _effort.Id);
        new ReviewWindow(_settings, _effort, state.InstalledRef) { Owner = this }.ShowDialog();
    }

    /// <summary>Re-works the fit score after the chosen graphics card changed.</summary>
    private void ApplySelectedGpu()
    {
        var before = _rig.GpuName;
        _rig = SystemInfo.Detect(_settings.GpuAdapter);
        if (!string.Equals(before, _rig.GpuName, StringComparison.Ordinal))
            DebugLog.Write("system", "fit now uses " + _rig.GpuName + " · " + _rig.VramGb + " GB VRAM");

        foreach (var row in _rows)
        {
            row.Effort.Vram = RecipeStore.TunedVram(row.Effort.Id);
            row.Effort.Fit = Score.Fit(row.Effort, _rig);
        }
        ApplySort();
        PortList.Items.Refresh();
        if (_effort is not null) BuildDetail();
    }

    private void OnClosingCleanup()
    {
        _mcpServer?.Stop();
        _mcpServer = null;
        DebugLog.Write("app", "closing · busy=" + _busy + " running=" + _running
                              + " port=" + (_effort?.Id ?? "none"));
        _console?.CloseWithoutPrompt();
        StopCurrentProcess();
        if (!_busy) return;

        _installCts?.Cancel();
        var id = _installingId;
        if (id is null) return;

        var state = PortStore.LoadState(_settings, id);
        state.Phase = "Failed";
        state.LastError = "interrupted";
        // The link may be half done; a retry has to relink rather than trust the old snapshot.
        state.Snapshot.Clear();
        PortStore.SaveState(_settings, id, state);
    }

    // ---------------------------------------------------------------- helpers

    private void AppendLog(string line)
    {
        var text = line.Length > 400 ? line[..400] : line;
        DebugLog.Write("launcher", text);
        _log.AppendLine(text);
        if (_log.Length > 200_000) _log.Remove(0, _log.Length - 150_000);
        if (_logVisible)
        {
            if (!_logTimer.IsEnabled) _logTimer.Start();
        }
        else
        {
            if (_logToggle is not null) _logToggle.IsEnabled = true;
            if (_copyLog is not null) _copyLog.IsEnabled = true;
        }
    }

    private void RefreshLogBox()
    {
        var hasLog = _log.Length > 0;
        if (_logToggle is not null)
        {
            _logToggle.IsEnabled = hasLog;
            _logToggle.Content = _logVisible ? "Hide log" : "Log";
        }
        if (_copyLog is not null) _copyLog.IsEnabled = hasLog;
        if (_logBox is null) return;

        var show = hasLog && _logVisible;
        _logBox.Visibility = show ? Visibility.Visible : Visibility.Collapsed;
        if (!show) return;

        _logBox.Text = _log.ToString();
        _logBox.ScrollToEnd();
    }

    private UIElement Chip(string text)
    {
        return new Border
        {
            Style = (Style)FindResource("Chip"),
            Child = new TextBlock
            {
                Text = text,
                FontFamily = new FontFamily("Cascadia Mono, Consolas"),
                FontSize = 11,
                Foreground = Brush("MutedBrush")
            }
        };
    }

    private static TextBlock Muted(string text) => new()
    {
        Text = text,
        Foreground = (Brush)Application.Current.FindResource("MutedBrush"),
        TextWrapping = TextWrapping.Wrap
    };

    private static SolidColorBrush Brush(string key) =>
        (SolidColorBrush)Application.Current.FindResource(key);

    /// <summary>Opens the public board: the same page the launcher reports to.</summary>
    private void ViceBoard_Click(object sender, RoutedEventArgs e) =>
        OpenPath(BoardClient.Website);

    private void Star_Click(object sender, RoutedEventArgs e) => OpenPath(StarAsk.Url);

    /// <summary>Asked once, after a run long enough to count as a real session with a port.</summary>
    private void MaybeAskForStar(TimeSpan ran)
    {
        if (!StarAsk.Due(ran, _settings.StarAsked)) return;
        _settings.StarAsked = true;
        PortStore.SaveSettings(_settings);

        var answer = Dialog.YesNo(this, "Star ViceLauncher?",
            "If ViceLauncher has done well for you, a star on GitHub helps other people find it.\n\n" +
            "Open the repository and leave one?",
            yes: "Open GitHub", no: "Not now");
        if (answer) OpenPath(StarAsk.Url);
    }

    /// <summary>After the third real session with a port, ask once whether to review it. A review is
    /// public, so this only appears when sharing is on, the same rule the Review button follows.</summary>
    private void MaybeAskForReview(Effort effort, PortState state, TimeSpan ran)
    {
        if (ran < TimeSpan.FromMinutes(1)) return;
        if (state.Runs <= 2 || state.ReviewAsked || _settings.ShareData != true) return;
        state.ReviewAsked = true;
        PortStore.SaveState(_settings, effort.Id, state);

        var answer = Dialog.YesNo(this, "Review " + effort.Name,
            $"You have run {effort.Name} {state.Runs} times.\n\n" +
            "Want to say how it ran? A review is one per port per day, and it shows the machine it ran on.",
            yes: "Write a review", no: "Not now");
        if (!answer) return;

        var fresh = PortStore.LoadState(_settings, effort.Id);
        new ReviewWindow(_settings, effort, fresh.InstalledRef) { Owner = this }.ShowDialog();
    }

    private void OpenPath(string path)
    {
        try
        {
            Process.Start(new ProcessStartInfo(path) { UseShellExecute = true });
        }
        catch (Exception ex)
        {
            StatusText.Text = "Could not open: " + ex.Message;
        }
    }

    public static string Shorten(string value, int max) =>
        value.Length <= max ? value : "…" + value[^Math.Max(0, max - 1)..];

    public static string Ago(DateTime utc)
    {
        var span = DateTime.UtcNow - utc;
        if (span.TotalSeconds < 45) return "just now";
        if (span.TotalMinutes < 60) return $"{(int)span.TotalMinutes} min ago";
        if (span.TotalHours < 24) return $"{(int)span.TotalHours} h ago";
        return $"{(int)span.TotalDays} d ago";
    }
}

public sealed class PortRow : INotifyPropertyChanged
{
    public enum UpdateState { Unknown, Checking, Current, Available }

    private string _phase;
    private UpdateState _updateState = UpdateState.Unknown;
    private DateTime? _checkedAt;

    public PortRow(Effort effort, PortState state, bool isBest)
    {
        Effort = effort;
        _phase = state.Phase;
        IsBest = isBest;
        Rank = effort.Rank.ToString("00");
    }

    public Effort Effort { get; }
    public bool IsBest { get; }
    public UpdateState UpdateStatus => _updateState;
    public DateTime? CheckedAt => _checkedAt;
    public bool NeedsUpdate => _updateState == UpdateState.Available;
    public string? UpdateUrl { get; private set; }
    public string? LatestRef { get; private set; }
    public string VersionLine { get; private set; } = "";
    public string VersionDetail { get; private set; } = "";

    /// <summary>Version in words for the table, so a fresh port does not look blank.</summary>
    public string VersionText => IsInstalled ? VersionShort : "";

    /// <summary>The row's own state, shown as a word in the table so it is not just a dot colour.</summary>
    public bool IsInstalled => _phase is "Ready" or "Running" or "Stopped";

    /// <summary>Just the tag or commit, for the table column.</summary>
    public string VersionShort
    {
        get
        {
            var cut = VersionLine.IndexOf(" · ", StringComparison.Ordinal);
            return cut > 0 ? VersionLine[..cut] : VersionLine;
        }
    }
    public string Rank { get; private set; }
    public string Name => Effort.Name;

    public bool IsNvidia =>
        Effort.Gpu.Any(g => Vendor(g) == "NVIDIA");

    /// <summary>The row carries a NATIVE LINUX badge instead of a GPU chip.</summary>
    public bool IsNativeLinux =>
        string.Equals(Effort.Platform, "linux", StringComparison.OrdinalIgnoreCase) || Effort.LinuxBadge;

    /// <summary>The repository is gone: the row says NUKED, and an install on disk is kept.</summary>
    public bool Nuked => Effort.RepoGone;

    public string NukedTip => "The repository is gone. Change the repository link in Tools, or wait for an update.";

    public void SetRepoGone()
    {
        OnPropertyChanged(nameof(Nuked));
        OnPropertyChanged(nameof(NukedTip));
    }


    private static string Vendor(string value)
    {
        var text = (value ?? "").Trim().ToUpperInvariant();
        if (text.Contains("NVIDIA") || text.Contains("GEFORCE") || text.Contains("RTX") || text.Contains("GTX"))
            return "NVIDIA";
        if (text.Contains("AMD") || text.Contains("RADEON")) return "AMD";
        if (text.Contains("INTEL") || text.Contains("ARC")) return "INTEL";
        return text;
    }

    public bool IsAmd =>
        Effort.Gpu.Any(g => Vendor(g) == "AMD");

    public bool IsIntel =>
        Effort.Gpu.Any(g => Vendor(g) == "INTEL");

    /// <summary>A port the tracker lists that this build has no recipe for.</summary>
    public bool Unsupported => !RecipeStore.HasRecipe(Effort.Id);

    private bool IsBuildWatch =>
        Effort.FromBuildWatch && !Effort.FromPortwatch && !RunnerCatalog.IsUserEntry(Effort.Id);

    public bool Warned => IsBuildWatch;

    public string WarnTip => IsBuildWatch
        ? "From Build Watch - may be outdated. Build Watch has shut down, so this port's information may be outdated."
        : "";

    public string GpuText => Effort.Gpu.Length > 0 ? string.Join(" / ", Effort.Gpu) : "any";

    /// <summary>The arrow beside the name: up since yesterday, down, or nothing to say.</summary>
    public string TrendText => Effort.Trend > 0 ? "▲" : Effort.Trend < 0 ? "▼" : "";

    public System.Windows.Visibility TrendVisibility =>
        Effort.Trend == 0 ? System.Windows.Visibility.Collapsed : System.Windows.Visibility.Visible;

    public string ReviewsText => Effort.BoardReviews > 0 ? Effort.BoardReviews + " rev" : "";

    public System.Windows.Visibility ReviewsVisibility =>
        Effort.BoardReviews == 0 ? System.Windows.Visibility.Collapsed : System.Windows.Visibility.Visible;

    public string TrendTip => Effort.Trend > 0
        ? "Further along than it was yesterday"
        : Effort.Trend < 0
            ? "Further behind than it was yesterday"
            : "";

    public System.Windows.Media.Brush TrendBrush => Effort.Trend >= 0
        ? (System.Windows.Media.Brush)System.Windows.Application.Current.FindResource("SuccessBrush")
        : (System.Windows.Media.Brush)System.Windows.Application.Current.FindResource("DangerBrush");
    public string FitText => Effort.Fps > 0 || Effort.Playable >= 1
        ? Effort.Fit.ToString()
        : "–";
    public string FpsText => Effort.Fps > 0 ? $"{Effort.Fps:0} fps" : "–";
    public string GraphicsText => Effort.Render > 0 && Effort.Fps > 0
        ? $"{Effort.Render * 100:0}%"
        : "–";

    public string FitTip => "";
    public string SpeedTip => "";
    public string GraphicsTip => "";
    public string PercentText => IsBuildWatch ? "" : Effort.Percent > 0 ? $"{Effort.Percent:0.#}%" : "\u2014";
    public string SizeText { get; private set; } = "–";

    private double _installPercent;
    private bool _installIndeterminate;
    private string _installDetail = "";

    /// <summary>The bar on the row itself: an install stays visible whichever port is on screen.</summary>
    public double InstallPercent => _installPercent;
    public bool InstallIndeterminate => _installIndeterminate;
    public string InstallDetail => _installDetail;
    public System.Windows.Visibility InstallVisibility =>
        string.IsNullOrEmpty(_installDetail) ? System.Windows.Visibility.Collapsed : System.Windows.Visibility.Visible;

    public void SetInstallProgress(bool active, double percent, bool indeterminate, string detail)
    {
        _installPercent = percent;
        _installIndeterminate = indeterminate;
        _installDetail = active ? detail : "";
        OnPropertyChanged(nameof(InstallPercent));
        OnPropertyChanged(nameof(InstallIndeterminate));
        OnPropertyChanged(nameof(InstallDetail));
        OnPropertyChanged(nameof(InstallVisibility));
    }

    /// <summary>Bytes on disk for the port's own files, or -1 when it is not installed.</summary>
    public void SetSize(long bytes)
    {
        SizeText = bytes < 0
            ? "–"
            : bytes >= 1024L * 1024 * 1024 ? $"{bytes / 1024.0 / 1024 / 1024:0.0} GB"
            : bytes >= 10L * 1024 * 1024 ? $"{bytes / 1024.0 / 1024:0} MB"
            : $"{Math.Max(1, bytes / 1024)} KB";

        OnPropertyChanged(nameof(SizeText));
    }

    public void SetRank(int rank)
    {
        Rank = rank.ToString("00");
        OnPropertyChanged(nameof(Rank));
    }

    public string UpdateLabel => _updateState switch
    {
        UpdateState.Checking => "checking for updates…",
        UpdateState.Current => "up to date",
        UpdateState.Available => "update available",
        _ => ""
    };

    public string Meta
    {
        get
        {
            if (IsBuildWatch)
            {
                if (Effort.Fps <= 0 && Effort.Playable < 1) return "no build";
                return $"fit {Effort.Fit} · {Effort.Fps:0} fps";
            }
            if (Effort.Fps <= 0 && Effort.Playable < 1)
                return $"no build · {Effort.Percent:0.#}%";
            return $"fit {Effort.Fit} · {Effort.Fps:0} fps · {Effort.Percent:0.#}%";
        }
    }

    public Brush DotBrush
    {
        get
        {
            return _updateState switch
            {
                UpdateState.Available when IsInstalled => (Brush)Application.Current.FindResource("WarnBrush"),
                UpdateState.Checking => (Brush)Application.Current.FindResource("MutedBrush"),
                _ => (Brush)Application.Current.FindResource(IsInstalled ? "SuccessBrush" : "DangerBrush")
            };
        }
    }

    public string DotTip
    {
        get
        {
            return _updateState switch
            {
                UpdateState.Available when IsInstalled => "Update available",
                UpdateState.Checking => "Checking for updates",
                _ => IsInstalled ? "Installed" : "Not installed"
            };
        }
    }

    public void SetChecking()
    {
        _updateState = UpdateState.Checking;
        _checkedAt = null;
        VersionLine = "";
        VersionDetail = "";
        OnPropertyChanged(nameof(UpdateStatus));
        OnPropertyChanged(nameof(UpdateLabel));
        OnPropertyChanged(nameof(NeedsUpdate));
        OnPropertyChanged(nameof(VersionLine));
        OnPropertyChanged(nameof(VersionShort));
        OnPropertyChanged(nameof(VersionText));
        OnPropertyChanged(nameof(DotBrush));
        OnPropertyChanged(nameof(DotTip));
    }

    public void SetUpdate(bool needsUpdate, string? url, string? latest, string versionLine, string versionDetail)
    {
        _updateState = needsUpdate ? UpdateState.Available : UpdateState.Current;
        _checkedAt = DateTime.UtcNow;
        UpdateUrl = url;
        LatestRef = latest;
        VersionLine = versionLine;
        VersionDetail = versionDetail;
        OnPropertyChanged(nameof(UpdateStatus));
        OnPropertyChanged(nameof(UpdateLabel));
        OnPropertyChanged(nameof(NeedsUpdate));
        OnPropertyChanged(nameof(VersionLine));
        OnPropertyChanged(nameof(VersionShort));
        OnPropertyChanged(nameof(VersionText));
        OnPropertyChanged(nameof(DotBrush));
        OnPropertyChanged(nameof(DotTip));
    }

    public void SetUnknown()
    {
        _updateState = UpdateState.Unknown;
        _checkedAt = DateTime.UtcNow;
        VersionLine = "";
        VersionDetail = "";
        OnPropertyChanged(nameof(UpdateStatus));
        OnPropertyChanged(nameof(UpdateLabel));
        OnPropertyChanged(nameof(NeedsUpdate));
        OnPropertyChanged(nameof(VersionLine));
        OnPropertyChanged(nameof(VersionShort));
        OnPropertyChanged(nameof(VersionText));
        OnPropertyChanged(nameof(DotBrush));
        OnPropertyChanged(nameof(DotTip));
    }

    public void SetPhase(string phase)
    {
        _phase = phase;
        OnPropertyChanged(nameof(IsInstalled));
        OnPropertyChanged(nameof(VersionText));
        OnPropertyChanged(nameof(DotBrush));
        OnPropertyChanged(nameof(DotTip));
    }

    /// <summary>True while this port's process is up: the row wears a turning outline then.</summary>
    public bool IsRunning { get; private set; }

    public void SetRunning(bool running)
    {
        if (IsRunning == running) return;
        IsRunning = running;
        OnPropertyChanged(nameof(IsRunning));
    }

    public void Update(PortState state, Effort effort)
    {
        _phase = state.Phase;
        OnPropertyChanged(nameof(IsInstalled));
        OnPropertyChanged(nameof(VersionText));
        OnPropertyChanged(nameof(DotBrush));
        OnPropertyChanged(nameof(DotTip));
    }

    public event PropertyChangedEventHandler? PropertyChanged;

    private void OnPropertyChanged(string name) => PropertyChanged?.Invoke(this, new PropertyChangedEventArgs(name));
}

