using System;
using System.IO;
using System.Threading.Tasks;
using System.Windows;
using System.Windows.Threading;
using ViceLauncher.Model;
using ViceLauncher.Services;
using Forms = System.Windows.Forms;

namespace ViceLauncher;

/// <summary>Shown once, when no game folder is configured yet: game folder, then ports folder.</summary>
public partial class FirstRunWindow : Window
{
    private readonly Settings _settings;
    private int _step;
    private string _gameFolder = "";
    private string _portsFolder = "";
    private int _scanSeq;

    private readonly DispatcherTimer _scanTimer = new() { Interval = TimeSpan.FromMilliseconds(450) };

    public FirstRunWindow(Settings settings)
    {
        InitializeComponent();
        SourceInitialized += (_, _) => WindowChrome.Apply(this);
        _settings = settings;

        _gameFolder = settings.GameFolder ?? "";

        GamePathBox.Text = _gameFolder;
        // Typing a path passes through "J:" and "J:\", each of which would walk the whole drive.
        _scanTimer.Tick += (_, _) => { _scanTimer.Stop(); _ = RefreshGameStateAsync(); };
        GamePathBox.TextChanged += (_, _) =>
        {
            _gameFolder = GamePathBox.Text.Trim();
            _scanTimer.Stop();
            _scanTimer.Start();
        };

        PortsPathBox.TextChanged += (_, _) =>
        {
            _portsFolder = PortsPathBox.Text.Trim();
            RefreshPortsState();
        };

        ShowStep(0);
    }

    private void ShowStep(int step)
    {
        _step = step;

        WelcomePanel.Visibility = step == 0 ? Visibility.Visible : Visibility.Collapsed;
        GamePanel.Visibility = step == 1 ? Visibility.Visible : Visibility.Collapsed;
        PortsPanel.Visibility = step == 2 ? Visibility.Visible : Visibility.Collapsed;

        StepText.Text = $"STEP {step + 1} OF 3";
        BackButton.IsEnabled = step > 0;
        NextButton.Content = step == 2 ? "Finish" : "Continue";
        StatusText.Text = "";

        StepTitle.Text = step switch
        {
            0 => "Two folders and you're set",
            1 => "Where is GTA VI?",
            _ => "Where should ports install?"
        };

        StepSub.Text = step switch
        {
            0 => "ViceLauncher installs the port projects you pick and starts them. It never touches your game files.",
            1 => "Choose the folder that holds your own GTA VI install.",
            _ => "Each port gets its own folder here, with your game files linked in."
        };

        if (step == 1) _ = RefreshGameStateAsync();
        if (step == 2)
        {
            if (string.IsNullOrWhiteSpace(_portsFolder) || !PortsPathBox.IsFocused)
            {
                _portsFolder = SuggestPortsFolder();
                PortsPathBox.Text = _portsFolder;
            }
            RefreshPortsState();
        }
    }

    private async void GameFind_Click(object sender, RoutedEventArgs e)
    {
        GameFind.IsEnabled = false;
        StageStatus("Looking for the game on your drives…");

        try
        {
            var cts = new System.Threading.CancellationTokenSource(TimeSpan.FromSeconds(45));
            var folder = await Task.Run(() => GameFolderFinder.Find(cts.Token));

            if (folder is null)
            {
                StageStatus("Could not find it automatically. Use Browse… to point at the folder.");
                return;
            }

            _gameFolder = folder;
            GamePathBox.Text = folder;
            _scanTimer.Stop();
            _ = RefreshGameStateAsync();
        }
        catch (OperationCanceledException)
        {
            StageStatus("The search took too long. Use Browse… to point at the folder.");
        }
        catch (Exception ex)
        {
            StageStatus("Could not search: " + ex.Message);
        }
        finally
        {
            GameFind.IsEnabled = true;
        }
    }

    private void StageStatus(string text)
    {
        GameScan.Text = text;
        GameScan.Foreground = Brush("MutedBrush");
    }

    private void GameBrowse_Click(object sender, RoutedEventArgs e)    {
        var picked = PickFolder("Select the folder that holds your GTA VI install. It is only ever read.", _gameFolder);
        if (picked is null) return;

        _gameFolder = picked;
        GamePathBox.Text = picked;
        _scanTimer.Stop();
        _ = RefreshGameStateAsync();
    }

    private void PortsBrowse_Click(object sender, RoutedEventArgs e)
    {
        var picked = PickFolder("Select the folder where ports should install.", _portsFolder);
        if (picked is null) return;

        _portsFolder = picked;
        PortsPathBox.Text = picked;
        RefreshPortsState();
    }

    private async Task RefreshGameStateAsync()
    {
        var folder = _gameFolder;
        var seq = ++_scanSeq;

        if (string.IsNullOrWhiteSpace(folder))
        {
            GameScan.Text = "Pick the folder that holds GTA VI to continue.";
            GameScan.Foreground = Brush("MutedBrush");
            NextButton.IsEnabled = false;
            return;
        }

        if (!Directory.Exists(folder))
        {
            GameScan.Text = "That folder does not exist.";
            GameScan.Foreground = Brush("DangerBrush");
            NextButton.IsEnabled = false;
            return;
        }

        GameScan.Text = "Counting game files…";
        GameScan.Foreground = Brush("MutedBrush");

        var scan = await Task.Run(() => SystemInfo.Scan(folder));
        if (seq != _scanSeq) return;

        if (scan.LooksLikeGame)
        {
            GameScan.Text = "Found " + scan.Summary;
            GameScan.Foreground = Brush("MutedBrush");
        }
        else
        {
            GameScan.Text = "No GTA VI files found here. You can continue, but installs will fail until this is right.";
            GameScan.Foreground = Brush("WarnBrush");
        }

        NextButton.IsEnabled = true;
    }

    private void RefreshPortsState()
    {
        var folder = _portsFolder;
        PortsHint.Text = string.IsNullOrWhiteSpace(_gameFolder)
            ? "Ports install here, on the same drive as the game so files can be linked instead of copied."
            : $"Ports install here. It has to be on {Path.GetPathRoot(_gameFolder)?.TrimEnd('\\')} so the game files can be linked instead of copied.";

        if (string.IsNullOrWhiteSpace(folder))
        {
            PortsScan.Text = "";
            NextButton.IsEnabled = false;
            return;
        }

        var gameRoot = Path.GetPathRoot(_gameFolder);
        var portsRoot = Path.GetPathRoot(folder);

        if (!string.Equals(gameRoot, portsRoot, StringComparison.OrdinalIgnoreCase))
        {
            PortsScan.Text = "This folder is on another drive. Pick one on the game's drive — hardlinks cannot cross drives.";
            PortsScan.Foreground = Brush("DangerBrush");
            NextButton.IsEnabled = false;
            return;
        }

        if (!string.IsNullOrWhiteSpace(_gameFolder) &&
            folder.TrimEnd('\\').StartsWith(_gameFolder.TrimEnd('\\') + "\\", StringComparison.OrdinalIgnoreCase))
        {
            PortsScan.Text = "This folder is inside your game folder. Choose a folder beside it instead.";
            PortsScan.Foreground = Brush("DangerBrush");
            NextButton.IsEnabled = false;
            return;
        }

        PortsScan.Text = "Ready. Ports will be installed in subfolders here.";
        PortsScan.Foreground = Brush("MutedBrush");
        NextButton.IsEnabled = true;
    }

    private void Next_Click(object sender, RoutedEventArgs e)
    {
        if (_step < 2)
        {
            if (_step == 1 && !Directory.Exists(_gameFolder)) return;
            ShowStep(_step + 1);
            return;
        }

        Finish();
    }

    private void Back_Click(object sender, RoutedEventArgs e)
    {
        if (_step > 0) ShowStep(_step - 1);
    }

    private void Finish()
    {
        try
        {
            Directory.CreateDirectory(_portsFolder);

            var suggested = SuggestPortsFolder();
            _settings.GameFolder = _gameFolder;
            _settings.WorkspaceRoot = string.Equals(_portsFolder.TrimEnd('\\'), suggested.TrimEnd('\\'), StringComparison.OrdinalIgnoreCase)
                ? null
                : _portsFolder;

            if (!PathService.IsWorkspaceSafe(_settings, out var reason))
            {
                StatusText.Text = reason;
                return;
            }

            PortStore.SaveSettings(_settings);

            // Prove the two folders before the first install has to: ticks for what is right,
            // and one line per thing that is not.
            try
            {
                var (title, body) = SetupCheck.Describe(SetupCheck.Run(_settings));
                new ErrorReportWindow("Setup check", body,
                    "Checked just now, using the folders you picked.", offerIssue: false,
                    externalUrl: null, header: title) { Owner = this }.ShowDialog();
            }
            catch (Exception ex)
            {
                DebugLog.Write("error", "first-run setup check: " + ex);
            }

            DialogResult = true;
            Close();
        }
        catch (Exception ex)
        {
            StatusText.Text = "Could not save: " + ex.Message;
        }
    }

    private string SuggestPortsFolder()
    {
        if (string.IsNullOrWhiteSpace(_gameFolder)) return "";
        return PathService.Workspace(new Settings { GameFolder = _gameFolder });
    }

    private static string? PickFolder(string description, string current)
    {
        using var dialog = new Forms.FolderBrowserDialog
        {
            Description = description,
            UseDescriptionForTitle = true,
            ShowNewFolderButton = true
        };

        if (!string.IsNullOrWhiteSpace(current) && Directory.Exists(current))
            dialog.SelectedPath = current;

        return dialog.ShowDialog() == Forms.DialogResult.OK && !string.IsNullOrWhiteSpace(dialog.SelectedPath)
            ? dialog.SelectedPath
            : null;
    }

    private static System.Windows.Media.SolidColorBrush Brush(string key) =>
        (System.Windows.Media.SolidColorBrush)Application.Current.FindResource(key);
}
