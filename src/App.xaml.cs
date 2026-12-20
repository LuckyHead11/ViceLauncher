using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Runtime.InteropServices;
using System.Threading;
using System.Threading.Tasks;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Controls.Primitives;
using System.Windows.Input;
using ViceLauncher.Services;

namespace ViceLauncher;

public partial class App : Application
{
    public static bool DarkTheme { get; private set; } = true;

    // Held for the life of the process; the installer's AppMutex uses the same name.
    private static Mutex? _instance;

    /// <summary>Dark, Light, System and the five extra palettes shipped in Theme/*.xaml.</summary>
    public static readonly (string Pref, string Name)[] ThemeOptions =
    {
        ("dark", "Dark"), ("light", "Light"), ("system", "System"), ("nord", "Nord"),
        ("tokyo", "Tokyo Night"), ("catppuccin", "Catppuccin Mocha"),
        ("gruvbox", "Gruvbox Dark"), ("rosepine", "Rosé Pine Dawn")
    };

    private static readonly Dictionary<string, (string File, bool Dark)> ThemeFiles = new()
    {
        ["dark"] = ("Dark.xaml", true), ["light"] = ("Light.xaml", false),
        ["nord"] = ("Nord.xaml", true), ["tokyo"] = ("TokyoNight.xaml", true),
        ["catppuccin"] = ("Catppuccin.xaml", true), ["gruvbox"] = ("Gruvbox.xaml", true),
        ["rosepine"] = ("RosePine.xaml", false)
    };

    /// <summary>Unknown saved values (e.g. an old custom theme id) fall back to Dark.</summary>
    public static string NormalizeTheme(string? preference)
    {
        var name = (preference ?? "dark").Trim().ToLowerInvariant();
        foreach (var option in ThemeOptions)
            if (option.Pref == name) return name;
        return "dark";
    }

    public void ApplyTheme(bool dark) => ApplyTheme(dark ? "dark" : "light");

    public void ApplyTheme(string preference)
    {
        var name = NormalizeTheme(preference);
        if (name == "system") name = SystemDark() ? "dark" : "light";
        if (!ThemeFiles.TryGetValue(name, out var theme)) theme = ("Dark.xaml", true);
        DarkTheme = theme.Dark;
        var source = new Uri("Theme/" + theme.File, UriKind.Relative);
        Resources.MergedDictionaries[0] = (ResourceDictionary)LoadComponent(source);
        while (Resources.MergedDictionaries.Count > 2)
            Resources.MergedDictionaries.RemoveAt(Resources.MergedDictionaries.Count - 1);
    }

    /// <summary>How far the cursor must travel before a mouse move counts as the player using it.</summary>
    private const double MouseMoveHint = 4;

    private static Point? _lastPointer;

    private static bool PointerMoved()
    {
        try
        {
            var point = Mouse.GetPosition(null);
            var last = _lastPointer;
            if (last is not { } before)
            {
                _lastPointer = point;
                return false;
            }
            // Do not move the reference on a sub-threshold event: a slow drag accumulates until it
            // counts, instead of resetting under the threshold on every event.
            if (Math.Abs(point.X - before.X) + Math.Abs(point.Y - before.Y) < MouseMoveHint)
                return false;
            _lastPointer = point;
            return true;
        }
        catch
        {
            return false;
        }
    }

    /// <summary>Windows' own light/dark setting, for the System appearance choice.</summary>
    public static bool SystemDark()
    {
        try
        {
            using var key = Microsoft.Win32.Registry.CurrentUser.OpenSubKey(
                @"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize");
            if (key?.GetValue("AppsUseLightTheme") is int light) return light == 0;
        }
        catch { }
        return true;
    }

    private static void LogCrash(object? error)
    {
        DebugLog.Write("error", error?.ToString());
        try
        {
            PathService.EnsureLocal();
            var path = Path.Combine(PathService.LocalRoot, "crash.log");
            var info = new FileInfo(path);
            if (info.Exists && info.Length > 1_000_000) File.Move(path, path + ".old", true);
            File.AppendAllText(path, DateTime.Now + " " + error + Environment.NewLine);
        }
        catch { }
    }

    /// <summary>One launcher per machine: two would share the settings and the port folders.</summary>
    private static bool FirstInstance()
    {
        // A test copy can run beside the real one: VICELAUNCHER_INSTANCE names its own mutex.
        var name = "ViceLauncher";
        var suffix = Environment.GetEnvironmentVariable("VICELAUNCHER_INSTANCE");
        if (!string.IsNullOrWhiteSpace(suffix)) name += "-" + suffix.Trim();
        _instance = new Mutex(true, name, out var first);
        if (first) return true;

        var existing = FindWindow(null, "ViceLauncher");
        if (existing != IntPtr.Zero)
        {
            ShowWindow(existing, 9);
            SetForegroundWindow(existing);
        }

        return false;
    }

    protected override void OnStartup(StartupEventArgs e)
    {
        base.OnStartup(e);

        PathService.InitPortable(AppContext.BaseDirectory);

        // Every window gets the controller focus ring, dialogs included.
        EventManager.RegisterClassHandler(typeof(Window), FrameworkElement.LoadedEvent,
            new RoutedEventHandler((sender, _) =>
            {
                Controls.FocusRing.Install((Window)sender);
                Controls.PadDialogs.Install((Window)sender);
            }));

        // A and B work in dialogs the same way as in the main window: enter the focused control,
        // or leave. The main window handles its own keys.
        EventManager.RegisterClassHandler(typeof(Window), Keyboard.PreviewKeyDownEvent,
            new KeyEventHandler((sender, args) =>
            {
                if (sender is not Window window || window is MainWindow || args.Handled) return;
                var key = args.Key == Key.System ? args.SystemKey : args.Key;
                if (Keyboard.FocusedElement is ComboBox open && open.IsDropDownOpen)
                {
                    // The open list owns the arrows and Enter; Escape closes the list, not the window.
                    if (key == Key.Escape)
                    {
                        open.IsDropDownOpen = false;
                        args.Handled = true;
                    }
                    return;
                }
                if (key == Key.Escape)
                {
                    // The console is a spectator: Back/View must not close it while the game runs.
                    // Stop is the way out; the mouse X still asks.
                    if (window is ConsoleWindow { PadCloseGuard: true })
                    {
                        args.Handled = true;
                        return;
                    }
                    args.Handled = true;
                    window.Close();
                }
                else if (key is Key.Up or Key.Down or Key.Left or Key.Right)
                {
                    if (Controls.PadFocus.Move(window, key)) args.Handled = true;
                }
                else if ((key is Key.Enter or Key.Return) && Keyboard.FocusedElement is ButtonBase button
                         && button.IsEnabled)
                {
                    Controls.PadInput.Press(button);
                    args.Handled = true;
                }
                else if ((key is Key.Enter or Key.Return) && Keyboard.FocusedElement is ComboBox combo
                         && combo.IsEnabled)
                {
                    combo.IsDropDownOpen = true;
                    args.Handled = true;
                }
            }));

        // The keyboard and mouse take the input back: the pad hints and its ring step aside until
        // the pad moves again. Keys the pad feeds are marked, so they do not count as typing.
        InputManager.Current.PreProcessInput += (_, args) =>
        {
            if (GamePad.Injecting) return;
            var input = args.StagingItem.Input;
            if (input is KeyEventArgs or MouseButtonEventArgs or MouseWheelEventArgs)
                GamePad.MarkUserInput();
            else if (input is MouseEventArgs && PointerMoved())
                GamePad.MarkUserInput();
        };

        DispatcherUnhandledException += (_, args) =>
        {
            LogCrash(args.Exception);
            MessageBox.Show(args.Exception.Message, "ViceLauncher", MessageBoxButton.OK, MessageBoxImage.Error);
            args.Handled = true;
        };

        // A faulted fire-and-forget task or a pool-thread crash used to vanish without a trace.
        AppDomain.CurrentDomain.UnhandledException += (_, args) => LogCrash(args.ExceptionObject);
        TaskScheduler.UnobservedTaskException += (_, args) =>
        {
            LogCrash(args.Exception);
            args.SetObserved();
        };

        PathService.MigrateLocal();
        // Before any HttpClient exists: one proxy chosen in Advanced settings, or the system's own.
        AppProxy.Install();
        var settings = PortStore.LoadSettings();
        AppProxy.Apply(settings);
        RunnerCatalog.Load();

        // Headless commands: no window, no single-instance check, exit code to the caller.
        if (Cli.Wants(e.Args))
        {
            Shutdown(Cli.Run(e.Args));
            return;
        }

        if (e.Args.Any(a => string.Equals(a, "--selftest", StringComparison.OrdinalIgnoreCase)))
        {
            Shutdown(SelfTest.Run());
            return;
        }

        // Development: draw the release-notes window from a file (or the sample) to check its layout.
        var previewAt = Array.FindIndex(e.Args,
            a => string.Equals(a, "--notes-preview", StringComparison.OrdinalIgnoreCase));
        if (previewAt >= 0)
        {
            ApplyTheme(SystemDark());
            var file = previewAt + 1 < e.Args.Length ? e.Args[previewAt + 1] : null;
            var text = file is not null && File.Exists(file)
                ? File.ReadAllText(file)
                : "# ViceLauncher 2.3.0\n\n## Highlights\n\n- **Session reports**: every play keeps its frame rates.\n"
                  + "- **A network proxy** in Settings → Advanced, on Windows and Linux.\n\n### New ports\n\n"
                  + "- **Larpcity** is CNF under its new name and repository (`https://git.larpcity.xyz/larpcity/larp`).\n"
                  + "- **larp-dilih** (RicerBoy) joins from its release.\n\n> A quote line, for the style.\n\n"
                  + "```\nVICELAUNCHER_SMOKE_SECONDS=5\n```\n\nA closing paragraph with a [link](https://example.com).";
            var preview = new WhatsNewWindow(new PendingNotes("v2.3.0", "ViceLauncher 2.3.0 — sessions, saves and a proxy",
                                                              text, "https://github.com/LuckyHead11/ViceLauncher/releases"));
            MainWindow = preview;
            // An optional output path renders the window to a PNG, so the layout can be checked
            // without a desktop screenshot (the window may be behind a lock screen).
            var outPath = previewAt + 2 < e.Args.Length ? e.Args[previewAt + 2] : null;
            if (outPath is not null)
            {
                preview.Loaded += async (_, _) =>
                {
                    await Task.Delay(500);
                    try
                    {
                        var content = (FrameworkElement)preview.Content;
                        var scale = 1.25;
                        var bitmap = new System.Windows.Media.Imaging.RenderTargetBitmap(
                            (int)(content.ActualWidth * scale), (int)(content.ActualHeight * scale),
                            96 * scale, 96 * scale, System.Windows.Media.PixelFormats.Pbgra32);
                        // The PNG has no window behind it: paint the window's own background first.
                        var background = new System.Windows.Media.DrawingVisual();
                        using (var dc = background.RenderOpen())
                            dc.DrawRectangle((System.Windows.Media.Brush)preview.FindResource("WindowBrush"), null,
                                             new Rect(0, 0, content.ActualWidth, content.ActualHeight));
                        bitmap.Render(background);
                        bitmap.Render(content);
                        var encoder = new System.Windows.Media.Imaging.PngBitmapEncoder();
                        encoder.Frames.Add(System.Windows.Media.Imaging.BitmapFrame.Create(bitmap));
                        using var stream = File.Create(outPath);
                        encoder.Save(stream);
                    }
                    catch (Exception ex)
                    {
                        LogCrash(ex);
                    }
                    Shutdown(0);
                };
            }
            preview.Show();
            return;
        }

        // Development: draw the session console to a PNG to check its layout and live stats.
        var consoleAt = Array.FindIndex(e.Args,
            a => string.Equals(a, "--console-preview", StringComparison.OrdinalIgnoreCase));
        if (consoleAt >= 0)
        {
            ApplyTheme(SystemDark());
            var outPath = consoleAt + 1 < e.Args.Length ? e.Args[consoleAt + 1] : null;
            var consoleSettings = new ViceLauncher.Model.Settings();
            var consoleEffort = new ViceLauncher.Model.Effort
            {
                Id = "larpcity", Name = "Larpcity", Gpu = new[] { "AMD" }
            };
            var consoleRig = new ViceLauncher.Model.Rig
            {
                GpuName = "AMD Radeon RX 9070 XT", Cpu = "AMD Ryzen 7 7700X", VramGb = 16, RamGb = 32
            };
            var recorder = new SessionRecorder(consoleSettings, consoleEffort, "v1.3.2", consoleRig);
            var preview = new ConsoleWindow("Larpcity", 16, 32, () => { }, recorder,
                                            consoleRig.GpuName, consoleRig.Cpu, "v1.3.2");
            MainWindow = preview;
            preview.Loaded += async (_, _) =>
            {
                preview.Append("[larp] shader cache ready");
                preview.Append("[larp] warn: frame pacing adjusted to 60 fps");
                var samples = new[]
                {
                    "frame times: 120 frames, median 13.4 ms, p95 16.1 ms, p99 21.0 ms",
                    "frame times: 120 frames, median 13.8 ms, p95 17.0 ms, p99 22.4 ms",
                    "frame times: 120 frames, median 14.1 ms, p95 17.8 ms, p99 24.0 ms",
                    "frame times: 120 frames, median 13.6 ms, p95 15.9 ms, p99 19.8 ms",
                    "frame times: 120 frames, median 13.2 ms, p95 15.5 ms, p99 18.7 ms",
                    "frame times: 120 frames, median 13.9 ms, p95 16.8 ms, p99 20.5 ms",
                    "frame times: 120 frames, median 14.3 ms, p95 18.2 ms, p99 26.2 ms",
                    "frame times: 120 frames, median 13.7 ms, p95 16.0 ms, p99 20.1 ms",
                };
                foreach (var sample in samples)
                {
                    recorder.Line(sample);
                    await Task.Delay(100);
                }
                await Task.Delay(700);
                if (outPath is not null)
                {
                    try
                    {
                        var content = (FrameworkElement)preview.Content;
                        var scale = 1.25;
                        var bitmap = new System.Windows.Media.Imaging.RenderTargetBitmap(
                            (int)(content.ActualWidth * scale), (int)(content.ActualHeight * scale),
                            96 * scale, 96 * scale, System.Windows.Media.PixelFormats.Pbgra32);
                        var background = new System.Windows.Media.DrawingVisual();
                        using (var dc = background.RenderOpen())
                            dc.DrawRectangle((System.Windows.Media.Brush)preview.FindResource("WindowBrush"), null,
                                             new Rect(0, 0, content.ActualWidth, content.ActualHeight));
                        bitmap.Render(background);
                        bitmap.Render(content);
                        var encoder = new System.Windows.Media.Imaging.PngBitmapEncoder();
                        encoder.Frames.Add(System.Windows.Media.Imaging.BitmapFrame.Create(bitmap));
                        using var stream = File.Create(outPath);
                        encoder.Save(stream);
                    }
                    catch (Exception ex) { LogCrash(ex); }
                }
                recorder.Dispose();
                Shutdown(0);
            };
            preview.Show();
            return;
        }

        // Development: draw the Sessions tab (and its first report) to PNG for the README.
        var sessionsAt = Array.FindIndex(e.Args,
            a => string.Equals(a, "--sessions-preview", StringComparison.OrdinalIgnoreCase));
        if (sessionsAt >= 0)
        {
            ApplyTheme(SystemDark());
            var folder = sessionsAt + 1 < e.Args.Length ? e.Args[sessionsAt + 1]
                : Path.Combine(PathService.LocalRoot, "screenshots");
            Directory.CreateDirectory(folder);
            var preview = new MainWindow();
            MainWindow = preview;
            preview.Loaded += async (_, _) =>
            {
                await Task.Delay(1200);
                try { preview.PreviewSessions(folder); }
                catch (Exception ex) { LogCrash(ex); }
                Shutdown(0);
            };
            preview.Show();
            return;
        }

        // Development: draw the Mods tab (and the first mod's page) to PNG for the README.
        var modsAt = Array.FindIndex(e.Args,
            a => string.Equals(a, "--mods-preview", StringComparison.OrdinalIgnoreCase));
        if (modsAt >= 0)
        {
            ApplyTheme(SystemDark());
            var folder = modsAt + 1 < e.Args.Length ? e.Args[modsAt + 1]
                : Path.Combine(PathService.LocalRoot, "screenshots");
            var previewPort = modsAt + 2 < e.Args.Length && !e.Args[modsAt + 2].StartsWith("--")
                ? e.Args[modsAt + 2] : null;
            var previewMod = modsAt + 3 < e.Args.Length && !e.Args[modsAt + 3].StartsWith("--")
                ? e.Args[modsAt + 3] : null;
            Directory.CreateDirectory(folder);
            var preview = new MainWindow { Height = 1340 };
            MainWindow = preview;
            preview.Loaded += async (_, _) =>
            {
                await Task.Delay(1600);
                try { await preview.PreviewMods(folder, previewPort, previewMod); }
                catch (Exception ex) { LogCrash(ex); }
                Shutdown(0);
            };
            preview.Show();
            return;
        }

        // Development: drive the mod page's install button on an unconfirmed port.
        if (e.Args.Any(a => string.Equals(a, "--mod-warning-test", StringComparison.OrdinalIgnoreCase)))
        {
            ApplyTheme(SystemDark());
            var preview = new MainWindow();
            MainWindow = preview;
            preview.Loaded += async (_, _) =>
            {
                await Task.Delay(2500);
                try { Console.WriteLine(await preview.ModWarningTest()); }
                catch (Exception ex) { Console.WriteLine("warning test failed: " + ex.Message); }
                Shutdown(0);
            };
            preview.Show();
            return;
        }

        // Development: report how long the window and the port list take to appear.
        if (e.Args.Any(a => string.Equals(a, "--startup-time", StringComparison.OrdinalIgnoreCase)))
        {
            ApplyTheme(SystemDark());
            var started = System.Diagnostics.Stopwatch.StartNew();
            long painted = -1;
            var preview = new MainWindow();
            MainWindow = preview;
            preview.ContentRendered += (_, _) => painted = started.ElapsedMilliseconds;
            preview.Loaded += async (_, _) =>
            {
                for (var i = 0; i < 600 && !preview.HasRows; i++) await Task.Delay(50);
                var rows = started.ElapsedMilliseconds;
                Console.WriteLine($"startup: painted={painted} ms, rows={rows} ms");
                Shutdown(0);
            };
            preview.Show();
            return;
        }

        // Development: draw the whole window (top bar and a tab) to a PNG.
        var uiAt = Array.FindIndex(e.Args,
            a => string.Equals(a, "--ui-preview", StringComparison.OrdinalIgnoreCase));
        if (uiAt >= 0)
        {
            ApplyTheme(SystemDark());
            var outPath = uiAt + 1 < e.Args.Length && !e.Args[uiAt + 1].StartsWith("--")
                ? e.Args[uiAt + 1]
                : Path.Combine(PathService.LocalRoot, "screenshots", "ui.png");
            var tab = uiAt + 2 < e.Args.Length && !e.Args[uiAt + 2].StartsWith("--")
                ? e.Args[uiAt + 2] : "play";
            Directory.CreateDirectory(Path.GetDirectoryName(Path.GetFullPath(outPath))!);
            var preview = new MainWindow();
            MainWindow = preview;
            preview.Loaded += async (_, _) =>
            {
                for (var i = 0; i < 200; i++)
                {
                    await Task.Delay(100);
                    if (i > 15 && preview.HasRows && ActivityCenter.Shared.Snapshot(0).Count == 0) break;
                }
                await Task.Delay(700);
                try { preview.PreviewUi(outPath, tab); }
                catch (Exception ex) { LogCrash(ex); }
                Shutdown(0);
            };
            preview.Show();
            return;
        }

        // Development: capture the tab hover/click animations as frames for a GIF.
        var animAt = Array.FindIndex(e.Args,
            a => string.Equals(a, "--ui-anim-preview", StringComparison.OrdinalIgnoreCase));
        if (animAt >= 0)
        {
            ApplyTheme(SystemDark());
            var folder = animAt + 1 < e.Args.Length && !e.Args[animAt + 1].StartsWith("--")
                ? e.Args[animAt + 1]
                : Path.Combine(Path.GetTempPath(), "vl-ui-anim");
            Directory.CreateDirectory(folder);
            var preview = new MainWindow();
            MainWindow = preview;
            preview.Loaded += async (_, _) =>
            {
                await Task.Delay(1200);
                try { await preview.PreviewTabAnimation(folder); }
                catch (Exception ex) { LogCrash(ex); }
                Shutdown(0);
            };
            preview.Show();
            return;
        }

        // Development: draw the port detail (its VERSION picker) to a PNG.
        var portAt = Array.FindIndex(e.Args,
            a => string.Equals(a, "--port-preview", StringComparison.OrdinalIgnoreCase));
        if (portAt >= 0)
        {
            ApplyTheme(SystemDark());
            var outPath = portAt + 1 < e.Args.Length ? e.Args[portAt + 1] : null;
            var previewId = portAt + 2 < e.Args.Length && !e.Args[portAt + 2].StartsWith("--")
                ? e.Args[portAt + 2] : null;
            var preview = new MainWindow();
            MainWindow = preview;
            preview.Loaded += async (_, _) =>
            {
                await Task.Delay(26000);
                try
                {
                    if (outPath is not null) preview.PreviewPort(outPath, previewId);
                }
                catch (Exception ex) { LogCrash(ex); }
                Shutdown(0);
            };
            preview.Show();
            return;
        }
        // Development: drive the pad through the real navigation handlers and report what moved.
        if (e.Args.Any(a => string.Equals(a, "--navtest", StringComparison.OrdinalIgnoreCase)))
        {
            ApplyTheme(SystemDark());
            var test = new MainWindow();
            MainWindow = test;
            test.Loaded += async (_, _) =>
            {
                for (var i = 0; i < 60 && !test.HasRows; i++) await Task.Delay(500);
                try { Shutdown(test.NavTest()); }
                catch (Exception ex) { LogCrash(ex); Shutdown(1); }
            };
            test.Show();
            return;
        }
        if (e.Args.Any(a => string.Equals(a, "--purge", StringComparison.OrdinalIgnoreCase)))
        {
            Purge();
            Shutdown(0);
            return;
        }

        if (!FirstInstance())
        {
            Shutdown();
            return;
        }

        // Before the first window: the notice, first-run and consent dialogs are navigable too.
        GamePad.Start();
        // First launch: ask for the two folders before anything else.
        DebugLog.Start(settings, e.Args);

        if (!settings.SeenHardlinkNotice)
        {
            // The first window shown becomes Application.MainWindow; without this its close would
            // end the app before the real window exists.
            ShutdownMode = ShutdownMode.OnExplicitShutdown;
            new NoticeWindow().ShowDialog();
            ShutdownMode = ShutdownMode.OnMainWindowClose;

            settings.SeenHardlinkNotice = true;
            PortStore.SaveSettings(settings);
        }

        if (string.IsNullOrWhiteSpace(settings.GameFolder))
        {
            // The first window shown becomes Application.MainWindow; with the default shutdown mode
            // its close would end the app before the real window exists.
            ShutdownMode = ShutdownMode.OnExplicitShutdown;
            var firstRun = new FirstRunWindow(settings);
            firstRun.ShowDialog();
            ShutdownMode = ShutdownMode.OnMainWindowClose;
        }

        // Last in the start sequence: the one question about sharing anonymous counts. It is asked
        // once per version while nobody has answered, and a no is final.
        if (settings.ShareData is null &&
            !string.Equals(settings.ShareAskedVersion, BoardClient.Version, StringComparison.Ordinal))
        {
            ShutdownMode = ShutdownMode.OnExplicitShutdown;
            var consent = new ConsentWindow(settings);
            consent.ShowDialog();
            ShutdownMode = ShutdownMode.OnMainWindowClose;

            if (consent.Share is { } answer)
            {
                settings.ShareData = answer;
                if (answer) BoardClient.InstallId(settings);
            }
            settings.ShareAskedVersion = BoardClient.Version;
            PortStore.SaveSettings(settings);
        }

        if (settings.ShareData == true) BoardClient.Start(settings);

        var window = new MainWindow();
        MainWindow = window;
        window.Show();
    }

    /// <summary>Deletes everything the app created except the game. Used by the uninstaller.</summary>
    private static void Purge()
    {
        var settings = PortStore.LoadSettings();
        if (PathService.IsWorkspaceSafe(settings, out _))
            Delete(PathService.Workspace(settings));
        Delete(PathService.LocalRoot);
    }

    private static void Delete(string path)
    {
        try
        {
            if (Directory.Exists(path)) Directory.Delete(path, true);
        }
        catch { }
    }

    protected override void OnExit(ExitEventArgs e)
    {
        GamePad.Stop();
        DebugLog.Stop();
        base.OnExit(e);
    }

    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    private static extern IntPtr FindWindow(string? className, string title);

    [DllImport("user32.dll")]
    private static extern bool ShowWindow(IntPtr hwnd, int command);

    [DllImport("user32.dll")]
    private static extern bool SetForegroundWindow(IntPtr hwnd);
}
