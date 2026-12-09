using System;
using System.Diagnostics;
using System.Windows;
using ViceLauncher.Controls;
using ViceLauncher.Services;

namespace ViceLauncher;

/// <summary>What an automatic update installed, shown once on the version that replaced it.</summary>
public partial class WhatsNewWindow : Window
{
    private readonly PendingNotes _notes;

    public WhatsNewWindow(PendingNotes notes)
    {
        InitializeComponent();
        SourceInitialized += (_, _) => WindowChrome.Apply(this);
        _notes = notes;

        TitleText.Text = "What's new in ViceLauncher " + notes.Tag.TrimStart('v', 'V');
        VersionText.Text = string.IsNullOrWhiteSpace(notes.Name)
            ? "This copy updated itself. Here is what changed."
            : notes.Name;
        NotesHost.Content = Markdown.View(string.IsNullOrWhiteSpace(notes.Notes)
            ? "No release notes were published."
            : notes.Notes);
        FootText.Text = "Updated automatically · " + notes.Tag;
        Loaded += (_, _) => DoneButton.Focus();
    }

    private void Release_Click(object sender, RoutedEventArgs e)
    {
        if (string.IsNullOrWhiteSpace(_notes.Url)) return;
        try { Process.Start(new ProcessStartInfo(_notes.Url) { UseShellExecute = true }); } catch { }
    }

    private void Done_Click(object sender, RoutedEventArgs e) => Close();
}
