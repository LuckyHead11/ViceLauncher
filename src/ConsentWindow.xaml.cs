using System;
using System.Diagnostics;
using System.Windows;
using System.Windows.Documents;
using ViceLauncher.Model;
using ViceLauncher.Services;

namespace ViceLauncher;

/// <summary>
/// The one question about sharing anonymous counts, asked in two steps: the offer, and — only if
/// someone says no — the plain answer to the doubt that made them say it. A no is final: the
/// launcher never asks again, including after an update.
/// </summary>
public partial class ConsentWindow : Window
{
    /// <summary>True to share, false for never again, null for "ask me later".</summary>
    public bool? Share { get; private set; }

    private readonly Settings _settings;
    private bool _secondStep;

    public ConsentWindow(Settings settings)
    {
        InitializeComponent();
        _settings = settings;
        SourceInitialized += (_, _) => WindowChrome.Apply(this);
        ShowStepOne();
        Loaded += (_, _) => YesButton.Focus();
    }

    private void ShowStepOne()
    {
        Head.Text = "Help make the ports' progress public?";
        Body.Text =
            "ViceLauncher can send a small report now and then: the CPU, RAM and GPU of this PC, " +
            "on Linux the name of your distribution, which port you have open, and how well it ran. It appears on the board with everyone " +
            "else's, so people can see which ports are worth trying." + Environment.NewLine + Environment.NewLine +
            "Never sent: your name or account, your game folder, your saves, your logs. Your IP address " +
            "is never recorded — the board keeps no access log.";

        _secondStep = false;
        Fine.Visibility = Visibility.Collapsed;
        LaterButton.Visibility = Visibility.Visible;
        BackButton.Visibility = Visibility.Collapsed;
        NoButton.Content = "No thanks";
        YesButton.Content = "Share anonymously";
    }

    private void ShowStepTwo()
    {
        _secondStep = true;
        Head.Text = "All of it is public";
        Body.Text =
            "Every field the launcher would send is published on the board, and you can read the whole " +
            "list — with an example — before you decide." + Environment.NewLine + Environment.NewLine +
            "Nothing in it is tied to your name, your account, or a machine beyond its CPU, RAM and GPU. " +
            "There is no way to trace a report back to a person.";

        Fine.Inlines.Clear();
        Fine.Inlines.Add(new Run("Every field, before you answer: "));
        var link = new Hyperlink(new Run("the privacy page"))
        {
            Foreground = (System.Windows.Media.Brush)FindResource("AccentBrush")
        };
        link.Click += (_, _) => Open(BoardClient.Website + "privacy.html");
        Fine.Inlines.Add(link);
        Fine.Visibility = Visibility.Visible;

        LaterButton.Visibility = Visibility.Collapsed;
        BackButton.Visibility = Visibility.Visible;
        NoButton.Content = "No, don't ask again";
        YesButton.Content = "Change my mind";
    }

    private static void Open(string url)
    {
        try { Process.Start(new ProcessStartInfo(url) { UseShellExecute = true }); }
        catch { }
    }

    private void No_Click(object sender, RoutedEventArgs e)
    {
        if (!_secondStep)
        {
            ShowStepTwo();
            return;
        }

        Share = false;
        Close();
    }

    private void Yes_Click(object sender, RoutedEventArgs e)
    {
        Share = true;
        Close();
    }

    private void Back_Click(object sender, RoutedEventArgs e) => ShowStepOne();

    private void Later_Click(object sender, RoutedEventArgs e)
    {
        Share = null;
        Close();
    }
}
