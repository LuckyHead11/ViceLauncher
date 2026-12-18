using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.Linq;
using System.Threading;
using System.Threading.Tasks;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Threading;
using ViceLauncher.Model;
using ViceLauncher.Services;
using Forms = System.Windows.Forms;

namespace ViceLauncher;

/// <summary>Presets, saves, shader warm-up, file checks and output folders for one port.</summary>
public partial class PortToolsWindow : Window
{
    private const string DefaultPreset = "Default";

    private readonly Settings _settings;
    private readonly Effort _effort;
    private readonly Recipe _recipe;
    private readonly GameFolderScan? _scan;
    private readonly PortState _state;
    private readonly Action<string> _log;
    private readonly PortPrefs _prefs;
    private readonly List<string> _presetNames = new();
    private readonly bool _locked;
    private bool _loading;

    private CancellationTokenSource? _prepCts;
    private readonly DispatcherTimer _memTimer = new() { Interval = TimeSpan.FromSeconds(1) };
    private DateTime _prepStart;
    private Process? _prepProcess;
    private bool _prepPaused;
    private bool _pausedByMemory;

    public PortToolsWindow(Settings settings, Effort effort, Recipe recipe, GameFolderScan? scan,
                           PortState state, Action<string> log, bool locked = false)
    {
        InitializeComponent();
        SourceInitialized += (_, _) => WindowChrome.Apply(this);

        _memTimer.Tick += (_, _) => GuardMemory();
        _settings = settings;
        _effort = effort;
        _recipe = recipe;
        _scan = scan;
        _state = state;
        _log = log;
        _locked = locked;
        _prefs = PortTools.LoadPrefs(settings, effort.Id);

        Title = effort.Name + " · tools";
        TitleText.Text = effort.Name + " · tools";

        SharedSaves.IsChecked = settings.SharedSaves;
        ShortcutNameBox.Text = "Play " + effort.Name;
        LogBox.ItemsSource = new[] { "Normal", "Debug", "Trace" };
        LogBox.SelectedItem = settings.LogLevel switch
        {
            "debug" => "Debug",
            "trace" => "Trace",
            _ => "Normal"
        };

        _loading = true;
        _presetNames.Add(DefaultPreset);
        foreach (var preset in recipe.Presets.Concat(_prefs.Presets))
        {
            if (!_presetNames.Contains(preset.Name, StringComparer.OrdinalIgnoreCase))
                _presetNames.Add(preset.Name);
        }

        PresetBox.ItemsSource = _presetNames;
        PresetBox.SelectedItem = _presetNames.FirstOrDefault(n =>
            n.Equals(_prefs.ActivePreset, StringComparison.OrdinalIgnoreCase)) ?? DefaultPreset;
        _loading = false;
        LoadPresetIntoBox();

        SavesPath.Text = PortTools.SaveDir(settings, effort.Id, recipe);

        var command = PortTools.ShaderCommand(settings, effort.Id, recipe);
        ShaderExeBox.Text = command.Exe;
        ShaderArgsBox.Text = command.Args;
        UpdateShaderState();

        CheckText.Text = state.Snapshot.Count > 0
            ? $"The install records {state.Snapshot.Count} game files."
            : "This port has no recorded install snapshot.";

        BuildLinks();

        if (!_locked) return;

        StatusText.Text = "Stop the port before changing presets, saves or shaders.";
        foreach (var control in new Control[]
                 {
                     PresetBox, PresetNameBox, EnvBox, SharedSaves, LogBox,
                     ShaderExeBox, ShaderArgsBox, SavePresetBtn, DeletePresetBtn,
                     ExportBtn, ImportZipBtn, ImportFolderBtn, SaveShaderBtn, RepairBtn, PauseButton, StopButton
                 })
        {
            control.IsEnabled = false;
        }
    }

    // ------------------------------------------------------------------ presets

    private void LoadPresetIntoBox()
    {
        var name = SelectedPreset();
        var preset = FindPreset(name);

        EnvBox.Text = preset is null
            ? Lines(_prefs.Env)
            : Lines(preset.Env);

        PresetArgsBox.Text = preset?.Args ?? (name == DefaultPreset ? _prefs.Args : "");
    }

    private LaunchPreset? FindPreset(string name)
    {
        if (string.IsNullOrWhiteSpace(name) || name.Equals(DefaultPreset, StringComparison.OrdinalIgnoreCase))
            return null;

        return _prefs.Presets.FirstOrDefault(p => p.Name.Equals(name, StringComparison.OrdinalIgnoreCase))
               ?? _recipe.Presets.FirstOrDefault(p => p.Name.Equals(name, StringComparison.OrdinalIgnoreCase));
    }

    private void Preset_Changed(object sender, SelectionChangedEventArgs e)
    {
        if (_loading) return;
        LoadPresetIntoBox();
    }

    private void SavePreset_Click(object sender, RoutedEventArgs e)
    {
        var typed = (PresetNameBox.Text ?? "").Trim();
        var name = typed.Length > 0 ? typed : SelectedPreset();

        var preset = new LaunchPreset
        {
            Name = name,
            Env = ParseEnv(EnvBox.Text),
            Args = PresetArgsBox.Text.Trim()
        };

        if (name.Equals(DefaultPreset, StringComparison.OrdinalIgnoreCase))
        {
            _prefs.Env = preset.Env;
            _prefs.Args = preset.Args;
            _prefs.ActivePreset = "";
        }
        else
        {
            var index = _prefs.Presets.FindIndex(p => p.Name.Equals(name, StringComparison.OrdinalIgnoreCase));
            if (index >= 0) _prefs.Presets[index] = preset;
            else _prefs.Presets.Add(preset);

            _prefs.ActivePreset = name;
            if (!_presetNames.Contains(name, StringComparer.OrdinalIgnoreCase))
                _presetNames.Add(name);

            _loading = true;
            PresetBox.ItemsSource = null;
            PresetBox.ItemsSource = _presetNames;
            PresetBox.SelectedItem = name;
            _loading = false;
            PresetNameBox.Text = "";
        }

        PortTools.SavePrefs(_settings, _effort.Id, _prefs);
        StatusText.Text = "Preset saved.";
    }

    private void DeletePreset_Click(object sender, RoutedEventArgs e)
    {
        var name = SelectedPreset();
        _prefs.Presets.RemoveAll(p => p.Name.Equals(name, StringComparison.OrdinalIgnoreCase));
        if (string.Equals(_prefs.ActivePreset, name, StringComparison.OrdinalIgnoreCase))
            _prefs.ActivePreset = "";

        PortTools.SavePrefs(_settings, _effort.Id, _prefs);
        _loading = true;
        _presetNames.RemoveAll(n => n.Equals(name, StringComparison.OrdinalIgnoreCase) &&
                                    !n.Equals(DefaultPreset, StringComparison.OrdinalIgnoreCase));
        PresetBox.ItemsSource = null;
        PresetBox.ItemsSource = _presetNames;
        PresetBox.SelectedItem = DefaultPreset;
        _loading = false;
        LoadPresetIntoBox();
        StatusText.Text = "Preset removed.";
    }

    // ------------------------------------------------------------------ saves

    private async void ExportSaves_Click(object sender, RoutedEventArgs e)
    {
        if (_locked) return;

        ExportBtn.IsEnabled = false;
        StatusText.Text = "Exporting saves…";
        var act = ActivityCenter.Shared.Start("Exporting saves for " + _effort.Name, "Writing the save archive…");
        try
        {
            var zip = await Task.Run(() => PortTools.ExportSaves(_settings, _effort.Id, _recipe));
            ActivityCenter.Shared.Complete(act, "Saves exported");
            StatusText.Text = "Saved to " + zip;
        }
        catch (Exception ex)
        {
            ActivityCenter.Shared.Fail(act, ex.Message);
            StatusText.Text = ex.Message;
        }
        finally
        {
            ExportBtn.IsEnabled = !_locked;
        }
    }

    private void ImportZip_Click(object sender, RoutedEventArgs e)
    {
        var dialog = new Microsoft.Win32.OpenFileDialog
        {
            Title = "Choose a save archive",
            Filter = "Zip archive (*.zip)|*.zip|All files (*.*)|*.*"
        };
        if (dialog.ShowDialog(this) != true) return;
        Import(dialog.FileName);
    }

    private void ImportFolder_Click(object sender, RoutedEventArgs e)
    {
        var folder = ModernPicker.PickFolder(this, "Choose the save folder to import");
        if (string.IsNullOrWhiteSpace(folder)) return;
        Import(folder);
    }

    private async void Import(string source)
    {
        if (_locked) return;
        var shared = PortTools.SaveRootOwners(_settings, _effort.Id, _recipe);
        if (shared.Count > 0 && !Dialog.Confirm(this, "Replace shared saves?",
                $"This save folder is also used by: {string.Join(", ", shared.Take(8))}"
                + (shared.Count > 8 ? $" and {shared.Count - 8} more" : "")
                + ". Importing replaces their saves too.", "Import anyway", destructive: true))
            return;

        ImportZipBtn.IsEnabled = false;
        ImportFolderBtn.IsEnabled = false;
        StatusText.Text = "Importing saves…";
        var act = ActivityCenter.Shared.Start("Importing saves into " + _effort.Name, "Restoring save files…");

        try
        {
            var backup = await Task.Run(() =>
                PortTools.ImportSaves(_settings, _effort.Id, _recipe, source, line =>
                {
                    ActivityCenter.Shared.Update(act, null, line);
                    _log(line);
                }));

            ActivityCenter.Shared.Complete(act, "Saves imported");
            StatusText.Text = backup.Length > 0
                ? "Imported. Previous saves: " + Path.GetFileName(backup)
                : "Imported.";
            SavesPath.Text = PortTools.SaveDir(_settings, _effort.Id, _recipe);
        }
        catch (Exception ex)
        {
            ActivityCenter.Shared.Fail(act, ex.Message);
            StatusText.Text = "Import failed: " + ex.Message;
        }
        finally
        {
            ImportZipBtn.IsEnabled = !_locked;
            ImportFolderBtn.IsEnabled = !_locked;
        }
    }

    /// <summary>Buttons for the files a port asks for but does not ship (Streamline, FidelityFX).</summary>
    private void BuildLinks()
    {
        var links = _recipe.Links.Where(l => !string.IsNullOrWhiteSpace(l.Url)).ToList();
        if (links.Count == 0) return;

        foreach (var link in links)
        {
            var button = new Button
            {
                Content = string.IsNullOrWhiteSpace(link.Label) ? link.Url : link.Label,
                Style = (Style)FindResource("Secondary"),
                Tag = link.Url,
                Margin = new Thickness(0, 0, 8, 0)
            };
            button.Click += (_, _) =>
            {
                try { Process.Start(new ProcessStartInfo((string)button.Tag) { UseShellExecute = true }); }
                catch (Exception ex) { StatusText.Text = "Could not open the page: " + ex.Message; }
            };
            LinksRow.Children.Add(button);
        }

        LinksNote.Text = links.Count == 1
            ? "Opens the page for a file this port asks for but does not ship."
            : "Pages for the files this port asks for but does not ship.";
        LinksPanel.Visibility = Visibility.Visible;
        LinksDivider.Visibility = Visibility.Visible;
    }

    private void ChangeRepo_Click(object sender, RoutedEventArgs e)
    {
        var current = _settings.RepoOverrides.TryGetValue(_effort.Id, out var saved)
            ? saved
            : _recipe.Repo;
        var window = new RepositoryWindow(_effort.Name, current) { Owner = this };
        if (window.ShowDialog() != true) return;

        var link = (window.Answer ?? "").Trim();
        if (link.Length == 0) _settings.RepoOverrides.Remove(_effort.Id);
        else _settings.RepoOverrides[_effort.Id] = link;
        PortStore.SaveSettings(_settings);

        if (link.Length > 0)
        {
            _recipe.Repo = link;
            if (string.IsNullOrWhiteSpace(_recipe.Homepage)) _recipe.Homepage = _recipe.WebUrl;
        }
        StatusText.Text = link.Length == 0
            ? "Using the shipped repository link."
            : "Repository link changed; the next install clones it.";
    }

    private void OpenLogs_Click(object sender, RoutedEventArgs e) => OpenLogFolder(null);

    private void OpenLatestLog_Click(object sender, RoutedEventArgs e) => OpenLogFolder("latest");

    private void OpenLogFolder(string? which)
    {
        try
        {
            var dir = PathService.LogsDir(_settings, _effort.Id);
            Directory.CreateDirectory(dir);
            if (which == "latest")
            {
                var file = Directory.EnumerateFiles(dir)
                    .OrderByDescending(File.GetLastWriteTimeUtc)
                    .FirstOrDefault();
                if (file is null)
                {
                    StatusText.Text = "No log file yet. Start the port once.";
                    return;
                }
                Process.Start(new ProcessStartInfo(file) { UseShellExecute = true });
                return;
            }
            Process.Start(new ProcessStartInfo(dir) { UseShellExecute = true });
        }
        catch (Exception ex)
        {
            StatusText.Text = "Could not open the logs: " + ex.Message;
        }
    }

    private void Shortcut_Click(object sender, RoutedEventArgs e)
    {
        var result = DesktopShortcuts.Create(_settings, _effort.Id, ShortcutNameBox.Text.Trim());
        ShortcutText.Text = result.Message;
        if (!result.Ok) return;
        try
        {
            System.Diagnostics.Process.Start(new System.Diagnostics.ProcessStartInfo(
                System.IO.Path.GetDirectoryName(result.Path!)!) { UseShellExecute = true });
        }
        catch
        {
            // the shortcut is saved even when the Desktop cannot be opened
        }
    }

    private void OpenSaves_Click(object sender, RoutedEventArgs e)
    {
        try
        {
            var dir = PortTools.SaveDir(_settings, _effort.Id, _recipe);
            Directory.CreateDirectory(dir);
            Process.Start(new ProcessStartInfo(dir) { UseShellExecute = true });
        }
        catch (Exception ex)
        {
            StatusText.Text = ex.Message;
        }
    }

    // ------------------------------------------------------------------ shaders

    private async void Prepare_Click(object sender, RoutedEventArgs e)
    {
        if (_prepCts is not null || _locked) return;

        _prepCts = new CancellationTokenSource();
        _prepPaused = false;
        _pausedByMemory = false;
        PauseButton.Content = "Pause";
        PauseButton.Visibility = Visibility.Visible;
        ShaderButton.IsEnabled = false;
        StopButton.Visibility = Visibility.Visible;
        _prepStart = DateTime.UtcNow;
        StatusText.Text = "Preparing shaders · 0:00";
        var act = ActivityCenter.Shared.Start("Preparing shaders for " + _effort.Name, "Warming shaders · 0:00");
        _memTimer.Start();

        try
        {
            var code = await PortTools.PrepareShadersAsync(_settings, _effort.Id, _recipe, line =>
            {
                ActivityCenter.Shared.Update(act, null, line.Length > 100 ? line[..100] : line);
                _log(line);
            }, _prepCts.Token,
                p => Dispatcher.BeginInvoke(new Action(() => _prepProcess = p)));
            if (code == 0) ActivityCenter.Shared.Complete(act, "Shader warm-up finished");
            else ActivityCenter.Shared.Fail(act, "Exited with code " + code);
            StatusText.Text = code == 0 ? "Shader warm-up finished." : "Shader warm-up exited with " + code + ".";
        }
        catch (OperationCanceledException)
        {
            ActivityCenter.Shared.Cancel(act, "Shader warm-up cancelled");
            StatusText.Text = "Shader warm-up cancelled.";
        }
        catch (Exception ex)
        {
            ActivityCenter.Shared.Fail(act, ex.Message);
            StatusText.Text = "Could not prepare shaders: " + ex.Message;
        }
        finally
        {
            _prepCts.Dispose();
            _prepCts = null;
            _memTimer.Stop();
            _prepProcess = null;
            _prepPaused = false;
            PauseButton.Visibility = Visibility.Collapsed;
            StopButton.Visibility = Visibility.Collapsed;
            UpdateShaderState();
        }
    }

    private void Stop_Click(object sender, RoutedEventArgs e)
    {
        _prepCts?.Cancel();
    }

    private void Pause_Click(object sender, RoutedEventArgs e)
    {
        var process = _prepProcess;
        if (process is null) return;

        if (_prepPaused)
        {
            if (!ProcessSuspender.Resume(process)) return;
            _prepPaused = false;
            _pausedByMemory = false;
            PauseButton.Content = "Pause";
            StatusText.Text = "Resumed.";
            return;
        }

        if (!ProcessSuspender.Suspend(process)) return;
        _prepPaused = true;
        _pausedByMemory = false;
        PauseButton.Content = "Resume";
        StatusText.Text = "Paused.";
    }

    /// <summary>Stops the warm-up while the PC is short of memory, and resumes it after.</summary>
    private void GuardMemory()
    {
        var process = _prepProcess;
        if (process is null) return;

        bool alive;
        try { alive = !process.HasExited; } catch { alive = false; }
        if (!alive)
        {
            _memTimer.Stop();
            return;
        }

        if (!_prepPaused)
        {
            var span = DateTime.UtcNow - _prepStart;
            StatusText.Text = $"Preparing shaders · {(int)span.TotalMinutes}:{span.Seconds:00}";
        }

        var free = SystemInfo.FreeRamGb();
        if (free < 0) return;

        if (free < 1.0 && !_prepPaused)
        {
            if (!ProcessSuspender.Suspend(process)) return;
            _prepPaused = true;
            _pausedByMemory = true;
            PauseButton.Content = "Resume";
            StatusText.Text = "Paused: under 1 GB of free memory.";
        }
        else if (free > 1.2 && _prepPaused && _pausedByMemory)
        {
            if (!ProcessSuspender.Resume(process)) return;
            _prepPaused = false;
            _pausedByMemory = false;
            PauseButton.Content = "Pause";
            StatusText.Text = "Resumed with memory free again.";
        }
    }

    private void SaveShader_Click(object sender, RoutedEventArgs e)
    {
        _prefs.ShaderExe = ShaderExeBox.Text.Trim();
        _prefs.ShaderArgs = ShaderArgsBox.Text.Trim();
        PortTools.SavePrefs(_settings, _effort.Id, _prefs);
        UpdateShaderState();
        StatusText.Text = "Warm-up command saved.";
    }

    private void UpdateShaderState()
    {
        var has = !string.IsNullOrWhiteSpace(ShaderExeBox.Text);
        var installed = _state.IsReady;

        ShaderButton.IsEnabled = !_locked && has && installed && _prepCts is null;
        ShaderText.Text = !installed
            ? "Install the port first; the warm-up program sits inside its own folder."
            : has
                ? "Runs the warm-up command once, so the first play does not spend its opening minutes compiling shaders."
                : "No warm-up command is known for this port. If it documents one, often a --precache style flag, put the program and its arguments here.";
    }

    // ------------------------------------------------------------------ files

    private async void Repair_Click(object sender, RoutedEventArgs e)
    {
        if (_locked) return;

        RepairBtn.IsEnabled = false;
        StatusText.Text = "Repairing…";
        var act = ActivityCenter.Shared.Start("Repairing " + _effort.Name, "Checking game files…");

        try
        {
            var result = await PortTools.RepairAsync(_settings, _effort.Id, _recipe, _state,
                line =>
                {
                    ActivityCenter.Shared.Update(act, null, line.Length > 100 ? line[..100] : line);
                    _log(line);
                }, CancellationToken.None);
            ActivityCenter.Shared.Complete(act, "Repair finished");
            CheckText.Text = $"Repair finished: {result.Linked} missing file{(result.Linked == 1 ? "" : "s")} linked, {result.Copied} copied, " +
                             $"{result.Skipped} skipped.";
            StatusText.Text = "Repair finished.";
        }
        catch (Exception ex)
        {
            ActivityCenter.Shared.Fail(act, ex.Message);
            StatusText.Text = "Repair failed: " + ex.Message;
        }
        finally
        {
            RepairBtn.IsEnabled = !_locked;
        }
    }

    private async void Check_Click(object sender, RoutedEventArgs e)
    {
        CheckText.Text = "Checking…";
        var act = ActivityCenter.Shared.Start("Checking game files for " + _effort.Name,
            "Reading the game folder…");

        var folder = _settings.GameFolder;
        var scan = _scan;
        try
        {
            if (!string.IsNullOrWhiteSpace(folder) && Directory.Exists(folder))
                scan = await Task.Run(() => SystemInfo.Scan(folder!));

            var warnings = Checksums.CheckGameFolder(_settings, _state, scan);
            if (scan is not null) warnings.AddRange(GameBuildCheck.Check(scan));

            ActivityCenter.Shared.Complete(act, warnings.Count == 0 ? "No problems found" : $"{warnings.Count} warning{(warnings.Count == 1 ? "" : "s")}");
            CheckText.Text = warnings.Count == 0
                ? "No problems found: the game folder is where the install expects it, and it matches a known build."
                : string.Join("\n", warnings.Select(w => "• " + w));
        }
        catch (Exception ex)
        {
            ActivityCenter.Shared.Fail(act, ex.Message);
            CheckText.Text = "Check failed: " + ex.Message;
        }
    }

    // ------------------------------------------------------------------ output

    private void OpenReports_Click(object sender, RoutedEventArgs e) => Open(Path.Combine(PortTools.OutputRoot(_settings), "reports"));

    private void OpenExports_Click(object sender, RoutedEventArgs e) => Open(Path.Combine(PortTools.OutputRoot(_settings), "saves"));

    private static void Open(string dir)
    {
        try
        {
            Directory.CreateDirectory(dir);
            Process.Start(new ProcessStartInfo(dir) { UseShellExecute = true });
        }
        catch
        {
            // a missing shell is not worth a dialog
        }
    }

    // ------------------------------------------------------------------ close

    private void Done_Click(object sender, RoutedEventArgs e) => Close();

    protected override void OnClosing(System.ComponentModel.CancelEventArgs e)
    {
        _prepCts?.Cancel();

        var name = SelectedPreset();
        var preset = FindPreset(name);
        var env = ParseEnv(EnvBox.Text);
        var args = PresetArgsBox.Text.Trim();

        if (preset is null)
        {
            _prefs.Env = env;
            _prefs.Args = args;
            _prefs.ActivePreset = "";
        }
        else
        {
            var index = _prefs.Presets.FindIndex(p => p.Name.Equals(preset.Name, StringComparison.OrdinalIgnoreCase));
            if (index >= 0)
            {
                _prefs.Presets[index].Env = env;
                _prefs.Presets[index].Args = args;
            }
            else
            {
                _prefs.Presets.Add(new LaunchPreset { Name = preset.Name, Env = env, Args = args });
            }

            _prefs.ActivePreset = preset.Name;
        }

        PortTools.SavePrefs(_settings, _effort.Id, _prefs);

        _settings.SharedSaves = SharedSaves.IsChecked == true;
        _settings.LogLevel = LogBox.SelectedItem switch
        {
            "Debug" => "debug",
            "Trace" => "trace",
            _ => "normal"
        };
        PortStore.SaveSettings(_settings);

        base.OnClosing(e);
    }

    // ------------------------------------------------------------------ helpers

    private string SelectedPreset() => PresetBox.SelectedItem as string ?? DefaultPreset;

    private static string Lines(Dictionary<string, string> env) =>
        string.Join(Environment.NewLine, env.OrderBy(p => p.Key, StringComparer.OrdinalIgnoreCase)
            .Select(p => p.Key + "=" + p.Value));

    private static Dictionary<string, string> ParseEnv(string text)
    {
        var env = new Dictionary<string, string>(StringComparer.OrdinalIgnoreCase);
        foreach (var raw in text.Split('\n'))
        {
            var line = raw.Trim();
            if (line.Length == 0 || line.StartsWith("#", StringComparison.Ordinal)) continue;

            var at = line.IndexOf('=');
            if (at <= 0) continue;
            env[line[..at].Trim()] = line[(at + 1)..].Trim();
        }

        return env;
    }
}
