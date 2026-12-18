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
    public NoticeWindow()
    {
        InitializeComponent();
        SourceInitialized += (_, _) => WindowChrome.Apply(this);

        AcceptButton.IsEnabled = true;
        AcceptButton.Content = "I understand";
        CountdownText.Text = "This is shown once. Close or press Escape to dismiss it.";

        Loaded += (_, _) => AcceptButton.Focus();
        PreviewKeyDown += (_, e) =>
        {
            if (e.Key == System.Windows.Input.Key.Escape) Close();
        };
    }

    private void Accept_Click(object sender, RoutedEventArgs e)
    {
        Close();
    }

    protected override void OnClosing(CancelEventArgs e)
    {
        base.OnClosing(e);
    }
}
