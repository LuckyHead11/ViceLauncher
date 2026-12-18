using System;
using System.Diagnostics;
using System.Reflection;
using System.Windows;
using ViceLauncher.Services;

namespace ViceLauncher;

/// <summary>Collects a title and a description, then opens GitHub's issue form prefilled as a suggestion.</summary>
public partial class SuggestionWindow : Window
{
    public SuggestionWindow()
    {
        InitializeComponent();
        SourceInitialized += (_, _) => WindowChrome.Apply(this);
        Loaded += (_, _) => TitleBox.Focus();
    }

    private static string Version =>
        (Assembly.GetExecutingAssembly().GetName().Version is { } v ? v.ToString(3) : "1.2.0");

    private static string Os => Environment.OSVersion.VersionString;

    private void Cancel_Click(object sender, RoutedEventArgs e) => Close();

    private void Send_Click(object sender, RoutedEventArgs e)
    {
        var title = TitleBox.Text.Trim();
        var body = BodyBox.Text.Trim();

        if (title.Length == 0)
        {
            StatusText.Text = "Give it a title first.";
            TitleBox.Focus();
            return;
        }
        if (body.Length == 0)
        {
            StatusText.Text = "Add a sentence or two about what it should do.";
            BodyBox.Focus();
            return;
        }

        try
        {
            Process.Start(new ProcessStartInfo(Suggestions.Url(title, body, Version, Os)) { UseShellExecute = true });
            StatusText.Text = "Opened in your browser with the suggestion tag. Edit it there, then press Submit.";
            SendButton.IsEnabled = false;
        }
        catch (Exception ex)
        {
            StatusText.Text = "Could not open the browser: " + ex.Message;
        }
    }
}
