using System;
using System.Diagnostics;
using System.Windows;
using ViceLauncher.Controls;
using ViceLauncher.Services;

namespace ViceLauncher;

/// <summary>Release notes: what an automatic update installed, or what changed in a port that just updated.</summary>
public partial class WhatsNewWindow : Window
{
    private readonly string _url;

    public WhatsNewWindow(PendingNotes notes)
        : this(
            "What's new in ViceLauncher " + notes.Tag.TrimStart('v', 'V'),
            string.IsNullOrWhiteSpace(notes.Name) ? "This copy updated itself. Here is what changed." : notes.Name,
            notes.Notes,
            notes.Url,
            "Updated automatically • " + notes.Tag,
            "UPDATED AUTOMATICALLY")
    {
    }

    /// <summary>A port's release notes after an update.</summary>
    public WhatsNewWindow(string title, string subtitle, string notes, string url, string foot,
                          string eyebrow = "PORT UPDATED")
    {
        InitializeComponent();
        SourceInitialized += (_, _) => WindowChrome.Apply(this);
        _url = url ?? "";
        Title = title;
        EyebrowText.Text = eyebrow;
        TitleText.Text = title;
        VersionText.Text = subtitle ?? "";
        VersionText.Visibility = string.IsNullOrWhiteSpace(VersionText.Text)
            ? Visibility.Collapsed
            : Visibility.Visible;
        NotesHost.Content = Markdown.View(string.IsNullOrWhiteSpace(notes)
            ? "No release notes were published."
            : notes);
        FootText.Text = foot ?? "";
        ReleaseButton.Visibility = string.IsNullOrWhiteSpace(_url) ? Visibility.Collapsed : Visibility.Visible;
        Loaded += (_, _) => DoneButton.Focus();
    }

    private void Release_Click(object sender, RoutedEventArgs e)
    {
        if (string.IsNullOrWhiteSpace(_url)) return;
        try { Process.Start(new ProcessStartInfo(_url) { UseShellExecute = true }); } catch { }
    }

    private void Done_Click(object sender, RoutedEventArgs e) => Close();
}
