using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Threading.Tasks;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Media;
using System.Windows.Media.Imaging;
using ViceLauncher.Model;
using ViceLauncher.Services;

namespace ViceLauncher;

/// <summary>The mods for one port: what is installed here, and what testers say works on it.</summary>
public sealed class PortModsWindow : Window
{
    private readonly Settings _settings;
    private readonly Effort _port;
    private readonly StackPanel _list = new();
    private readonly TextBlock _status = new();

    public PortModsWindow(Settings settings, Effort port)
    {
        _settings = settings;
        _port = port;
        Title = "Mods — " + port.Name;
        Width = 760;
        Height = 680;
        WindowStartupLocation = WindowStartupLocation.CenterOwner;
        Background = Res("WindowBrush");
        FontFamily = new FontFamily("Segoe UI Variable Text, Segoe UI");

        var root = new DockPanel { Margin = new Thickness(22, 18, 22, 16) };

        var head = new StackPanel();
        head.Children.Add(new TextBlock
        {
            Text = "MODS FOR",
            Style = (Style)FindResource("ColHead")
        });
        head.Children.Add(new TextBlock
        {
            Text = port.Name,
            FontSize = 26,
            FontWeight = FontWeights.SemiBold,
            Margin = new Thickness(0, 3, 0, 0)
        });
        head.Children.Add(new TextBlock
        {
            Text = "Only mods the PortWatch testers say work on this port, plus everything already installed here. Green cards are installed.",
            Style = (Style)FindResource("Meta"),
            TextWrapping = TextWrapping.Wrap,
            Margin = new Thickness(0, 5, 0, 0)
        });
        DockPanel.SetDock(head, Dock.Top);
        root.Children.Add(head);

        var foot = new DockPanel { Margin = new Thickness(0, 10, 0, 0) };
        var close = new Button
        {
            Style = (Style)FindResource("Secondary"),
            Content = "Close",
            Padding = new Thickness(14, 7, 14, 7),
            HorizontalAlignment = HorizontalAlignment.Right
        };
        close.Click += (_, _) => Close();
        DockPanel.SetDock(close, Dock.Right);
        foot.Children.Add(close);
        _status.Style = (Style)FindResource("Meta");
        _status.VerticalAlignment = VerticalAlignment.Center;
        foot.Children.Add(_status);
        DockPanel.SetDock(foot, Dock.Bottom);
        root.Children.Add(foot);

        root.Children.Add(new ScrollViewer
        {
            VerticalScrollBarVisibility = ScrollBarVisibility.Auto,
            HorizontalScrollBarVisibility = ScrollBarVisibility.Disabled,
            Margin = new Thickness(0, 14, 0, 0),
            Content = _list
        });
        Content = root;
        Loaded += async (_, _) => await FillAsync();
    }

    private static Brush Res(string key) =>
        Application.Current.TryFindResource(key) as Brush ?? Brushes.Transparent;

    private async Task FillAsync()
    {
        _list.Children.Clear();
        _status.Text = "Reading the catalogue…";
        ModsResult catalogue;
        try
        {
            catalogue = await ModsCatalog.LoadAsync(false);
        }
        catch (Exception ex)
        {
            _status.Text = "Could not read the catalogue: " + ex.Message;
            return;
        }

        var installed = ModInstaller.Installed()
            .Where(m => m.PortId.Equals(_port.Id, StringComparison.OrdinalIgnoreCase))
            .ToList();
        var installedIds = installed.Select(m => m.ModId).ToHashSet(StringComparer.OrdinalIgnoreCase);
        var works = catalogue.Mods
            .Where(m => m.IsInstallable
                        && ModMatch.AnswerFor(m, _port.Id, _port.Name)?.Works == true)
            .ToList();

        _list.Children.Add(Section("INSTALLED ON THIS PORT", installed.Count));
        if (installed.Count == 0)
            _list.Children.Add(Hint("Nothing installed on this port yet. Add one below."));
        foreach (var entry in installed)
            _list.Children.Add(InstalledRow(entry));

        _list.Children.Add(Section("WORKS ON THIS PORT", works.Count));
        if (works.Count == 0)
            _list.Children.Add(Hint("No mod in the catalogue has a working tester answer for this port yet."));
        foreach (var mod in works)
            _list.Children.Add(ModRow(mod, installedIds.Contains(mod.Id)));

        _status.Text = $"{installed.Count} installed · {works.Count} work here";
    }

    private UIElement Section(string text, int count)
    {
        var line = new DockPanel { Margin = new Thickness(0, 12, 0, 7) };
        var right = new TextBlock
        {
            Text = count.ToString(),
            Style = (Style)FindResource("Mono"),
            Foreground = Res("MutedBrush"),
            VerticalAlignment = VerticalAlignment.Center
        };
        DockPanel.SetDock(right, Dock.Right);
        line.Children.Add(right);
        line.Children.Add(new TextBlock { Text = text, Style = (Style)FindResource("ColHead") });
        return line;
    }

    private UIElement Hint(string text) => new TextBlock
    {
        Text = text,
        Style = (Style)FindResource("Meta"),
        TextWrapping = TextWrapping.Wrap,
        Margin = new Thickness(0, 0, 0, 6)
    };

    private UIElement InstalledRow(InstalledMod entry)
    {
        var (border, panel) = Row(entry.Name, $"Installed · {entry.Version}", true);
        var remove = new Button
        {
            Style = (Style)FindResource("Secondary"),
            Content = "Uninstall",
            Padding = new Thickness(12, 5, 12, 5),
            Margin = new Thickness(12, 0, 0, 0),
            VerticalAlignment = VerticalAlignment.Center
        };
        remove.Click += (_, _) =>
        {
            if (MessageBox.Show($"Uninstall {entry.Name} from {_port.Name}? Its files are deleted.",
                    "ViceLauncher", MessageBoxButton.YesNo, MessageBoxImage.Question) != MessageBoxResult.Yes)
                return;
            ModInstaller.Remove(_settings, _port.Id, entry.ModId);
            _ = FillAsync();
        };
        DockPanel.SetDock(remove, Dock.Right);
        panel.Children.Insert(0, remove);
        return border;
    }

    private UIElement ModRow(ModEntry mod, bool installed)
    {
        var subtitle = $"{mod.Category} · {(installed ? "installed here" : "works here")}";
        var (border, panel) = Row(mod.Name, subtitle, installed);
        var action = new Button
        {
            Style = (Style)FindResource("Secondary"),
            Content = installed ? "Reinstall" : "Add",
            Padding = new Thickness(14, 5, 14, 5),
            Margin = new Thickness(12, 0, 0, 0),
            VerticalAlignment = VerticalAlignment.Center,
            Background = Res("SuccessBrush"),
            Foreground = Brushes.White,
            BorderBrush = Res("SuccessBrush")
        };
        action.Click += async (_, _) =>
        {
            action.IsEnabled = false;
            action.Content = "Adding…";
            _status.Text = "Adding " + mod.Name + "…";
            try
            {
                var result = await ModInstaller.InstallAsync(_settings, mod, _port.Id);
                _status.Text = $"{result.Files} file(s) added to {result.Folder}.";
                await FillAsync();
            }
            catch (Exception ex)
            {
                _status.Text = "Could not add " + mod.Name + ": " + ex.Message;
                action.IsEnabled = true;
                action.Content = installed ? "Reinstall" : "Add";
            }
        };
        DockPanel.SetDock(action, Dock.Right);
        panel.Children.Insert(0, action);
        return border;
    }

    private (Border Border, DockPanel Panel) Row(string title, string subtitle, bool installed)
    {
        var stack = new StackPanel();
        stack.Children.Add(new TextBlock
        {
            Text = title,
            FontSize = 14,
            FontWeight = FontWeights.SemiBold,
            TextTrimming = TextTrimming.CharacterEllipsis
        });
        stack.Children.Add(new TextBlock
        {
            Text = subtitle,
            Style = (Style)FindResource("Meta"),
            Margin = new Thickness(0, 2, 0, 0)
        });
        var row = new DockPanel { LastChildFill = true };
        row.Children.Add(stack);
        var border = new Border
        {
            Background = Res("PanelBrush"),
            BorderBrush = installed ? Res("SuccessBrush") : Res("LineBrush"),
            BorderThickness = new Thickness(installed ? 2 : 1),
            CornerRadius = new CornerRadius(10),
            Padding = new Thickness(14, 10, 14, 10),
            Margin = new Thickness(0, 0, 0, 6),
            Child = row
        };
        return (border, row);
    }

    /// <summary>Development: draw this window's content to a PNG.</summary>
    public void Render(string path)
    {
        UpdateLayout();
        var width = ActualWidth;
        var height = ActualHeight;
        if (width < 10 || height < 10) return;
        var bitmap = new RenderTargetBitmap((int)width, (int)height, 96, 96, PixelFormats.Pbgra32);
        var backdrop = new DrawingVisual();
        using (var dc = backdrop.RenderOpen())
            dc.DrawRectangle(Background, null, new Rect(0, 0, width, height));
        bitmap.Render(backdrop);
        bitmap.Render(this);
        var encoder = new PngBitmapEncoder();
        encoder.Frames.Add(BitmapFrame.Create(bitmap));
        using var stream = File.Create(path);
        encoder.Save(stream);
    }
}
