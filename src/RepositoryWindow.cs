using System.Windows;
using System.Windows.Controls;
using System.Windows.Media;

namespace ViceLauncher;

/// <summary>Asks for the repository link a port should use instead of the one it ships with.</summary>
public sealed class RepositoryWindow : Window
{
    private readonly TextBox _box;

    public string? Answer { get; private set; }

    public RepositoryWindow(string portName, string current)
    {
        Title = "Repository link for " + portName;
        Width = 560;
        SizeToContent = SizeToContent.Height;
        ResizeMode = ResizeMode.NoResize;
        WindowStartupLocation = WindowStartupLocation.CenterOwner;
        Background = (Brush)Application.Current.FindResource("WindowBrush");
        Foreground = (Brush)Application.Current.FindResource("TextBrush");

        var root = new StackPanel { Margin = new Thickness(18) };
        root.Children.Add(new TextBlock
        {
            Text = "Use another copy of this project when the listed repository is gone. " +
                   "An owner/name pair or a full URL both work; an empty box restores the shipped link.",
            TextWrapping = TextWrapping.Wrap,
            Foreground = (Brush)Application.Current.FindResource("MutedBrush"),
            Margin = new Thickness(0, 0, 0, 10)
        });

        _box = new TextBox { Text = current, Padding = new Thickness(7, 4, 7, 4), FontSize = 12 };
        root.Children.Add(_box);

        var buttons = new StackPanel
        {
            Orientation = Orientation.Horizontal,
            HorizontalAlignment = HorizontalAlignment.Right,
            Margin = new Thickness(0, 14, 0, 0)
        };

        var clear = new Button
        {
            Content = "Use the shipped link",
            Style = (Style)FindResource("Ghost"),
            Margin = new Thickness(0, 0, 8, 0)
        };
        clear.Click += (_, _) => Finish("");
        buttons.Children.Add(clear);

        var cancel = new Button
        {
            Content = "Cancel",
            Style = (Style)FindResource("Ghost"),
            Margin = new Thickness(0, 0, 8, 0),
            IsCancel = true
        };
        cancel.Click += (_, _) => Close();
        buttons.Children.Add(cancel);

        var save = new Button { Content = "Save", Style = (Style)FindResource("Secondary"), IsDefault = true };
        save.Click += (_, _) => Finish(_box.Text);
        buttons.Children.Add(save);

        root.Children.Add(buttons);
        Content = root;
        Loaded += (_, _) => _box.Focus();
    }

    private void Finish(string link)
    {
        Answer = link.Trim();
        DialogResult = true;
    }
}
