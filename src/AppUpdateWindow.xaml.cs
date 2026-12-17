using System;
using System.Threading;
using System.Windows;
using ViceLauncher.Controls;
using ViceLauncher.Services;

namespace ViceLauncher;

public partial class AppUpdateWindow : Window
{
    private readonly AppRelease _release;

    public bool Updated { get; private set; }

    public AppUpdateWindow(AppRelease release)
    {
        InitializeComponent();
        SourceInitialized += (_, _) => WindowChrome.Apply(this);
        _release = release;

        TitleText.Text = "ViceLauncher " + release.Tag + " is available";
        VersionText.Text = "You have " + AppUpdater.Current.ToString(3) + " · "
                           + (release.Name.Length > 0 ? release.Name : release.Tag);
        NotesHost.Content = Markdown.View(string.IsNullOrWhiteSpace(release.Notes)
            ? "No release notes were published."
            : release.Notes);
        StatusText.Text = release.Size > 0
            ? $"{release.AssetName} · {release.Size / 1024.0 / 1024:0.0} MB"
            : release.AssetName;
    }

    private async void Install_Click(object sender, RoutedEventArgs e)
    {
        InstallButton.IsEnabled = false;
        LaterButton.IsEnabled = false;
        Bar.Visibility = Visibility.Visible;

        try
        {
            var started = System.Diagnostics.Stopwatch.StartNew();
            var progress = new Progress<double>(p =>
            {
                Bar.Value = p;
                StatusText.Text = $"Downloading · {p:0}%{TransferEta.Suffix(p / 100.0, started.Elapsed)}";
            });

            var setup = await AppUpdater.DownloadAsync(_release, progress, CancellationToken.None);
            StatusText.Text = "Installing and restarting…";
            AppUpdater.ApplyAndRestart(setup);
            Updated = true;
            Close();
        }
        catch (Exception ex)
        {
            StatusText.Text = "Update failed: " + ex.Message;
            Bar.Visibility = Visibility.Collapsed;
            InstallButton.IsEnabled = true;
            LaterButton.IsEnabled = true;
        }
    }

    private void Later_Click(object sender, RoutedEventArgs e) => Close();
}
