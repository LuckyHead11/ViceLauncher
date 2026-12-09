using System.Windows;

namespace ViceLauncher;

/// <summary>A confirmation the pad can answer: Cancel, then the action. Escape cancels.</summary>
public partial class ConfirmWindow : Window
{
    public bool Confirmed { get; private set; }

    public ConfirmWindow(string title, string message, string detail, string ok)
    {
        InitializeComponent();
        SourceInitialized += (_, _) => WindowChrome.Apply(this);
        Title = title;
        Head.Text = message;
        Body.Text = detail;
        OkButton.Content = ok;
        Loaded += (_, _) => CancelButton.Focus();
    }

    private void Ok_Click(object sender, RoutedEventArgs e)
    {
        Confirmed = true;
        Close();
    }

    private void Cancel_Click(object sender, RoutedEventArgs e) => Close();
}
