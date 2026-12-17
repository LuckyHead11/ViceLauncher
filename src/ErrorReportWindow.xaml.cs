using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Linq;
using System.Threading;
using System.Windows;
using System.Windows.Controls;
using ViceLauncher.Services;

namespace ViceLauncher;

/// <summary>One thing the user can do about this failure, offered beside the details.</summary>
public sealed record FixAction(string Label, Action Run, bool Primary = false);

public partial class ErrorReportWindow : Window
{
    private readonly string _title;
    private readonly string _body;
    private readonly string? _externalUrl;
    private readonly string? _portReportUrl;
    private readonly Func<string, string?>? _saveDiagnostics;

    public ErrorReportWindow(string title, string body, string subtitle,
                             bool offerIssue = true,
                             string? externalUrl = null,
                             string header = "Something went wrong",
                             Func<string, string?>? saveDiagnostics = null,
                             string? portReportUrl = null,
                             IEnumerable<FixAction>? fixes = null)
    {
        InitializeComponent();
        SourceInitialized += (_, _) => WindowChrome.Apply(this);
        _title = title;
        _body = body;
        _externalUrl = offerIssue ? null : externalUrl;
        _portReportUrl = portReportUrl;
        _saveDiagnostics = saveDiagnostics;

        if (saveDiagnostics is null) DiagnosticsButton.Visibility = Visibility.Collapsed;
        if (portReportUrl is null) PortReportButton.Visibility = Visibility.Collapsed;

        foreach (var fix in fixes ?? Enumerable.Empty<FixAction>())
        {
            var button = new Button
            {
                Content = fix.Label,
                Style = (Style)FindResource(fix.Primary ? "Primary" : "Secondary"),
                Margin = new Thickness(0, 0, 8, 0),
                MinWidth = 96
            };
            var action = fix.Run;
            button.Click += (_, _) =>
            {
                Close();
                try { action(); }
                catch (Exception ex) { Dialog.Info(this, "Could not run it", ex.Message); }
            };
            FixRow.Children.Add(button);
        }
        FixRow.Visibility = FixRow.Children.Count > 0 ? Visibility.Visible : Visibility.Collapsed;

        HeaderText.Text = header;
        SubtitleText.Text = subtitle;
        DetailsBox.Text = body;

        if (offerIssue) return;

        // Not our bug: keep the details and the log, drop the invitation to report it to us.
        Title = header;
        DetailsLabel.Text = "DETAILS";
        ExportNote.Visibility = Visibility.Collapsed;
        SearchButton.Visibility = Visibility.Collapsed;

        if (string.IsNullOrWhiteSpace(externalUrl)) IssueButton.Visibility = Visibility.Collapsed;
        else IssueButton.Content = "Open port page";
    }

    private async void Issue_Click(object sender, RoutedEventArgs e)
    {
        if (_externalUrl is not null)
        {
            try
            {
                Process.Start(new ProcessStartInfo(_externalUrl) { UseShellExecute = true });
            }
            catch (Exception ex)
            {
                StatusText.Text = "Could not open the browser: " + ex.Message;
            }

            return;
        }

        IssueButton.IsEnabled = false;
        StatusText.Text = "Checking for a newer version first...";
        AppRelease? release = null;
        try
        {
            using var cts = new CancellationTokenSource(TimeSpan.FromSeconds(8));
            release = await AppUpdater.LatestAsync(cts.Token);
        }
        catch
        {
            // Offline or timed out: never block a report on the update check.
        }
        if (release is null)
        {
            OpenIssueInBrowser();
            return;
        }

        IssueButton.IsEnabled = true;
        StatusText.Text = "";
        var choice = Dialog.Show(this, "Update available",
            $"ViceLauncher {release.Tag} is available",
            $"You are using ViceLauncher {AppUpdater.Current.ToString(3)}. This issue may already be fixed in the "
            + "newer version — update first, then try again if it still happens.",
            new DialogChoice("Cancel", "cancel", Cancel: true),
            new DialogChoice("Send anyway", "send"),
            new DialogChoice("Update first", "update", Primary: true));
        if (choice == "send")
        {
            OpenIssueInBrowser();
        }
        else if (choice == "update")
        {
            var dialog = new AppUpdateWindow(release) { Owner = this };
            dialog.ShowDialog();
            if (dialog.Updated)
            {
                Application.Current.Shutdown();
                return;
            }
            StatusText.Text = "Update not installed. Try again if the issue still happens.";
        }
        else
        {
            StatusText.Text = "Not sent. Update first, then try again if the issue still happens.";
        }
    }

    private void OpenIssueInBrowser()
    {
        try
        {
            ErrorReporter.OpenIssue(_title, _body);
            StatusText.Text = "Opened in your browser. Review it, then submit.";
            IssueButton.IsEnabled = false;
        }
        catch (Exception ex)
        {
            StatusText.Text = "Could not open the browser: " + ex.Message;
            IssueButton.IsEnabled = true;
        }
    }

    private void PortReport_Click(object sender, RoutedEventArgs e)
    {
        if (_portReportUrl is null) return;

        try
        {
            Process.Start(new ProcessStartInfo(_portReportUrl) { UseShellExecute = true });
            StatusText.Text = "Opened the port-crash form with the exit code and log filled in.";
            PortReportButton.IsEnabled = false;
        }
        catch (Exception ex)
        {
            StatusText.Text = "Could not open the browser: " + ex.Message;
        }
    }

    private void Search_Click(object sender, RoutedEventArgs e)    {
        try
        {
            var line = _body.Split('\n').FirstOrDefault(l => l.Trim().Length > 0)?.Trim() ?? _title;
            if (line.Length > 80) line = line[..80];

            var url = "https://github.com/LuckyHead11/ViceLauncher/issues?q=" +
                      Uri.EscapeDataString("is:issue " + line);
            Process.Start(new ProcessStartInfo(url) { UseShellExecute = true });
            StatusText.Text = "Opened the issue search — check the list before filing a new one.";
        }
        catch (Exception ex)
        {
            StatusText.Text = "Could not open the browser: " + ex.Message;
        }
    }

    private void Diagnostics_Click(object sender, RoutedEventArgs e)
    {
        if (_saveDiagnostics is null) return;

        try
        {
            var path = _saveDiagnostics(_body);
            StatusText.Text = string.IsNullOrWhiteSpace(path)
                ? "Could not write the diagnostics file."
                : "Saved to " + path;
        }
        catch (Exception ex)
        {
            StatusText.Text = "Could not save diagnostics: " + ex.Message;
        }
    }

    private void Copy_Click(object sender, RoutedEventArgs e)
    {
        try
        {
            Clipboard.SetText(_body);
            StatusText.Text = "Details copied.";
        }
        catch (Exception ex)
        {
            StatusText.Text = "Could not copy: " + ex.Message;
        }
    }

    private void Close_Click(object sender, RoutedEventArgs e) => Close();
}
