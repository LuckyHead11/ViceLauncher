using System;
using System.ComponentModel;
using System.Windows;
using System.Windows.Threading;

namespace ViceLauncher;

/// <summary>
/// Shown once, before the first run wizard: the workspace looks huge in Explorer because it links
/// the game's files, and people need to know that figure is not space they lose.
/// </summary>
public partial class NoticeWindow : Window
{
    private const int Seconds = 7;

    private readonly DispatcherTimer _timer = new() { Interval = TimeSpan.FromSeconds(1) };
    private int _left = Seconds;
    private bool _accepted;

    public NoticeWindow()
    {
        InitializeComponent();
        SourceInitialized += (_, _) => WindowChrome.Apply(this);

        UpdateCountdown();
        _timer.Tick += (_, _) =>
        {
            _left--;
            UpdateCountdown();
        };
        _timer.Start();

        Loaded += (_, _) => AcceptButton.Focus();
    }

    private void UpdateCountdown()
    {
        if (_left > 0)
        {
            AcceptButton.IsEnabled = false;
            AcceptButton.Content = $"I understand ({_left})";
            CountdownText.Text = "Read the note above; the button unlocks in a moment.";
            return;
        }

        _timer.Stop();
        AcceptButton.IsEnabled = true;
        AcceptButton.Content = "I understand";
        CountdownText.Text = "This is shown once.";
    }

    private void Accept_Click(object sender, RoutedEventArgs e)
    {
        if (!AcceptButton.IsEnabled) return;
        _accepted = true;
        Close();
    }

    protected override void OnClosing(CancelEventArgs e)
    {
        // The only way out is the button, after the countdown.
        if (!_accepted) e.Cancel = true;
        base.OnClosing(e);
    }
}
