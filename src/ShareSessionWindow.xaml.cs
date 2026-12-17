using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Media;
using System.Windows.Media.Imaging;
using ViceLauncher.Model;
using ViceLauncher.Services;

namespace ViceLauncher;

/// <summary>
/// One share: the exact facts that go with the report, and the screenshots the player chooses to
/// include. At most five go to the board; every one stays in the local library either way.
/// </summary>
public partial class ShareSessionWindow : Window
{
    private sealed class Choice
    {
        public string Path { get; init; } = "";
        public double At { get; init; } = -1;
        public Button Card { get; init; } = null!;
        public Image Picture { get; init; } = null!;
        public Border Badge { get; init; } = null!;
        public bool Selected { get; set; }
    }

    private readonly Settings _settings;
    private readonly SessionReport _report;
    private readonly List<Choice> _choices = new();
    private Button? _firstCard;
    private bool _sending;

    /// <summary>True once the board accepted the report.</summary>
    public bool Shared { get; private set; }

    public string ResultMessage { get; private set; } = "";

    public ShareSessionWindow(Settings settings, SessionReport report)
    {
        InitializeComponent();
        SourceInitialized += (_, _) => WindowChrome.Apply(this);
        _settings = settings;
        _report = report;

        PortLine.Text = $"{report.PortName} · {report.StartedText}";
        MetaLine.Text = $"{report.DurationText} · build {report.Build}";
        Title = "Share " + report.PortName;

        var machine = report.Machine.Split('·', StringSplitOptions.RemoveEmptyEntries | StringSplitOptions.TrimEntries);
        Fact("Launcher", BoardClient.Version);
        Fact("Playtime", report.DurationText);
        Fact("System", "Windows");
        Fact("GPU", machine.ElementAtOrDefault(0) is { Length: > 0 } gpu
            ? gpu
            : string.Join("/", report.Gpu));
        Fact("CPU", machine.ElementAtOrDefault(1) is { Length: > 0 } cpu ? cpu : "—");
        Fact("RAM", machine.ElementAtOrDefault(2) is { Length: > 0 } ram ? ram : "—");

        BuildShots();
        UpdateSelection();
        Loaded += (_, _) => (_firstCard ?? (Button)SendButton).Focus();
    }

    private void Fact(string label, string value)
    {
        var cell = new StackPanel { Margin = new Thickness(0, 0, 12, 10) };
        cell.Children.Add(new TextBlock
        {
            Text = label.ToUpperInvariant(),
            Style = (Style)FindResource("ColHead"),
            FontSize = 8.5
        });
        cell.Children.Add(new TextBlock
        {
            Text = value,
            Margin = new Thickness(0, 2, 0, 0),
            TextTrimming = TextTrimming.CharacterEllipsis,
            ToolTip = value
        });
        Facts.Children.Add(cell);
    }

    private void BuildShots()
    {
        for (var i = 0; i < _report.Shots.Count; i++)
        {
            var path = SessionStore.ShotPath(_settings, _report.PortId, _report.Shots[i]);
            if (!File.Exists(path)) continue;
            var at = i < _report.ShotSeconds.Count ? _report.ShotSeconds[i] : -1;
            var choice = MakeChoice(path, at, i);
            _choices.Add(choice);
            ShotGrid.Children.Add(choice.Card);
        }

        if (_choices.Count == 0)
        {
            EmptyShots.Visibility = Visibility.Visible;
            ShotHint.Visibility = Visibility.Collapsed;
            CountText.Text = "none kept";
            return;
        }
        CountText.Text = $"{_choices.Count} kept";
    }

    private Choice MakeChoice(string path, double at, int index)
    {
        var picture = new Image
        {
            Height = 126,
            Stretch = Stretch.UniformToFill,
            Source = LoadPicture(path),
            ToolTip = "Open " + Path.GetFileName(path)
        };

        var badge = new Border
        {
            Width = 24,
            Height = 24,
            CornerRadius = new CornerRadius(12),
            Background = (Brush)FindResource("AccentBrush"),
            HorizontalAlignment = HorizontalAlignment.Right,
            VerticalAlignment = VerticalAlignment.Top,
            Margin = new Thickness(6),
            Visibility = Visibility.Collapsed,
            Child = new TextBlock
            {
                Text = "✓",
                Foreground = (Brush)FindResource("AccentTextBrush"),
                FontWeight = FontWeights.Bold,
                HorizontalAlignment = HorizontalAlignment.Center,
                VerticalAlignment = VerticalAlignment.Center
            }
        };

        var frame = new Grid();
        frame.Children.Add(picture);
        frame.Children.Add(badge);

        var caption = new TextBlock
        {
            Text = Caption(at, index),
            Style = (Style)FindResource("Meta"),
            FontSize = 11,
            Margin = new Thickness(4, 6, 4, 3)
        };

        var body = new StackPanel();
        body.Children.Add(frame);
        body.Children.Add(caption);

        var card = new Button
        {
            Style = (Style)FindResource("ShotCard"),
            Width = 224,
            Margin = new Thickness(0, 0, 10, 10),
            BorderBrush = (Brush)FindResource("LineBrush"),
            BorderThickness = new Thickness(2),
            Content = body
        };

        var choice = new Choice
        {
            Path = path,
            At = at,
            Card = card,
            Picture = picture,
            Badge = badge
        };
        card.Click += (_, _) => Toggle(choice);
        card.MouseEnter += (_, _) =>
        {
            if (!choice.Selected) card.BorderBrush = (Brush)FindResource("AccentBrush");
        };
        card.MouseLeave += (_, _) =>
        {
            if (!choice.Selected) card.BorderBrush = (Brush)FindResource("LineBrush");
        };
        _firstCard ??= card;
        return choice;
    }

    private static BitmapImage? LoadPicture(string path)
    {
        try
        {
            var image = new BitmapImage();
            image.BeginInit();
            image.CacheOption = BitmapCacheOption.OnLoad;
            image.DecodePixelWidth = 448;
            image.UriSource = new Uri(path);
            image.EndInit();
            image.Freeze();
            return image;
        }
        catch
        {
            return null;
        }
    }

    private static string Caption(double at, int index)
    {
        if (at < 0) return $"Screenshot {index + 1}";
        return $"{SessionFormat.Clock(at)} into the session";
    }

    private void Toggle(Choice choice)
    {
        if (_sending || Shared) return;
        if (!choice.Selected)
        {
            if (_choices.Count(c => c.Selected) >= SessionShots.UploadMax)
            {
                Message.Foreground = (Brush)FindResource("WarnBrush");
                Message.Text = "Five is the most one session can carry. Untick one to choose another.";
                return;
            }
            choice.Selected = true;
        }
        else
        {
            choice.Selected = false;
        }
        Message.Text = "";
        choice.Card.BorderBrush = (Brush)FindResource(choice.Selected ? "AccentBrush" : "LineBrush");
        choice.Badge.Visibility = choice.Selected ? Visibility.Visible : Visibility.Collapsed;
        UpdateSelection();
    }

    private void UpdateSelection()
    {
        var chosen = _choices.Count(c => c.Selected);
        CountText.Text = _choices.Count == 0
            ? "none kept"
            : chosen == 0 ? $"{_choices.Count} kept" : $"{chosen} of {SessionShots.UploadMax} chosen";
        SendButton.Content = chosen == 0
            ? "Share report"
            : $"Share {chosen} screenshot{(chosen == 1 ? "" : "s")}";
        var full = chosen >= SessionShots.UploadMax;
        foreach (var choice in _choices)
            choice.Picture.Opacity = full && !choice.Selected ? 0.4 : 1;
    }

    private async void Send_Click(object sender, RoutedEventArgs e)
    {
        if (Shared)
        {
            Close();
            return;
        }
        if (_sending) return;
        _sending = true;
        SendButton.IsEnabled = false;
        CancelButton.IsEnabled = false;
        Message.Foreground = (Brush)FindResource("MutedBrush");
        Message.Text = "Sharing…";

        var shots = _choices.Where(c => c.Selected).OrderBy(c => c.At < 0 ? 0 : c.At)
            .Select(c => new BoardClient.SessionShot(c.Path, Math.Max(0, c.At)))
            .ToList();
        var act = ActivityCenter.Shared.Start("Sharing session report",
            shots.Count > 0 ? $"Uploading the report and {shots.Count} screenshot(s)…" : "Uploading the report…");
        try
        {
            var result = await BoardClient.ShareSessionAsync(_settings, _report, shots);
            ResultMessage = result.Message;
            Message.Text = result.Message;
            if (!result.Ok)
            {
                ActivityCenter.Shared.Fail(act, result.Message);
                Message.Foreground = (Brush)FindResource("WarnBrush");
                SendButton.IsEnabled = true;
                CancelButton.IsEnabled = true;
                return;
            }
            ActivityCenter.Shared.Complete(act, "Report shared");
            Shared = true;
            Message.Foreground = (Brush)FindResource("SuccessBrush");
            CancelButton.Visibility = Visibility.Collapsed;
            SendButton.Content = "Done";
            SendButton.IsEnabled = true;
        }
        catch (Exception ex)
        {
            ActivityCenter.Shared.Fail(act, ex.Message);
            Message.Foreground = (Brush)FindResource("WarnBrush");
            Message.Text = "Could not share: " + ex.Message;
            SendButton.IsEnabled = true;
            CancelButton.IsEnabled = true;
        }
        finally
        {
            _sending = false;
        }
    }

    private void Cancel_Click(object sender, RoutedEventArgs e) => Close();
}
