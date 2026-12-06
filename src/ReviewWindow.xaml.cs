using System;
using System.Collections.Generic;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Media;
using ViceLauncher.Model;
using ViceLauncher.Services;

namespace ViceLauncher;

/// <summary>
/// One review: a verdict, two optional numbers, and a fixed list of what went wrong. No free text,
/// so there is nothing to moderate and nothing that can identify anyone.
/// </summary>
public partial class ReviewWindow : Window
{
    /// <summary>What these ports actually do. Taken from their own issue trackers, not invented.</summary>
    private static readonly (string Id, string Label)[] Issues =
    {
        ("crash", "Crashes"),
        ("fps", "Very low fps"),
        ("stutter", "Stutter"),
        ("black", "Black screen"),
        ("missing", "Missing faces"),
        ("stretched", "Stretched shapes"),
        ("lighting", "Lighting"),
        ("audio", "Audio"),
        ("controller", "Controller"),
        ("loading", "Stuck loading")
    };

    /// <summary>How far the build got, in the trackers' own words.</summary>
    private static readonly (string Id, string Label)[] Stages =
    {
        ("menu", "Menu only"),
        ("prologue", "Prologue"),
        ("ingame", "In-game"),
        ("mission", "Missions")
    };

    private static readonly string[] Verdicts = { "Broken", "Poor", "Playable", "Good", "Great" };

    private readonly Settings _settings;
    private readonly Effort _port;
    private readonly string? _build;
    private readonly List<Button> _verdictButtons = new();
    private readonly List<Button> _stageButtons = new();
    private readonly List<CheckBox> _issueBoxes = new();
    private int _verdict;
    private string? _stage;
    private bool _sending;

    public ReviewWindow(Settings settings, Effort port, string? build)
    {
        InitializeComponent();
        _settings = settings;
        _port = port;
        _build = build;

        SourceInitialized += (_, _) => WindowChrome.Apply(this);
        PortLine.Text = $"{port.Name} · {port.Id}";

        for (var i = 1; i <= Verdicts.Length; i++)
        {
            var score = i;
            var button = new Button
            {
                Style = (Style)FindResource("Secondary"),
                Content = Verdicts[i - 1],
                Margin = new Thickness(0, 0, 6, 0),
                MinWidth = 96
            };
            button.Click += (_, _) => Choose(score);
            _verdictButtons.Add(button);
            VerdictRow.Children.Add(button);
        }

        foreach (var (id, label) in Stages)
        {
            var stage = id;
            var button = new Button
            {
                Style = (Style)FindResource("Secondary"),
                Content = label,
                Margin = new Thickness(0, 0, 6, 0),
                MinWidth = 104
            };
            button.Click += (_, _) => ChooseStage(stage, button);
            _stageButtons.Add(button);
            ReachedRow.Children.Add(button);
        }

        foreach (var (id, label) in Issues)
        {
            var box = new CheckBox
            {
                Style = (Style)FindResource("Check"),
                Content = label,
                Tag = id,
                Margin = new Thickness(0, 0, 16, 6)
            };
            _issueBoxes.Add(box);
            IssueRow.Children.Add(box);
        }

        var rig = SystemInfo.Detect(settings.GpuAdapter);
        PublicLine.Text =
            "This review is public, and shows the machine it ran on: " +
            $"{rig.Cpu} · {rig.RamGb} GB RAM · {rig.GpuName}. It carries no name and no address, " +
            "and you can write another for this port tomorrow.";
    }

    private void Choose(int score)
    {
        _verdict = score;
        for (var i = 0; i < _verdictButtons.Count; i++)
        {
            var chosen = i + 1 == score;
            _verdictButtons[i].Background = (Brush)FindResource(chosen ? "AccentBrush" : "PanelBrush");
            _verdictButtons[i].Foreground = (Brush)FindResource(chosen ? "AccentTextBrush" : "TextBrush");
        }
        Message.Visibility = Visibility.Collapsed;
    }

    private void ChooseStage(string stage, Button chosen)
    {
        _stage = stage;
        foreach (var button in _stageButtons)
        {
            var on = ReferenceEquals(button, chosen);
            button.Background = (Brush)FindResource(on ? "AccentBrush" : "PanelBrush");
            button.Foreground = (Brush)FindResource(on ? "AccentTextBrush" : "TextBrush");
        }
        Message.Visibility = Visibility.Collapsed;
    }

    private async void Send_Click(object sender, RoutedEventArgs e)
    {
        if (_verdict == 0)
        {
            Show("Pick how it ran first.");
            return;
        }

        int? fps = null;
        if (!string.IsNullOrWhiteSpace(FpsBox.Text))
        {
            if (!int.TryParse(FpsBox.Text.Trim(), out var parsed) || parsed < 1 || parsed > 2000)
            {
                Show("Frames per second should be a number between 1 and 2000, or left empty.");
                return;
            }
            fps = parsed;
        }

        var issues = new List<string>();
        foreach (var box in _issueBoxes)
            if (box.IsChecked == true) issues.Add((string)box.Tag);

        _sending = true;
        SendButton.IsEnabled = false;
        CancelButton.IsEnabled = false;
        SendButton.Content = "Sending…";

        var answer = await BoardClient.ReviewAsync(_settings, new BoardClient.ReviewRequest(
            _port.Id, _port.Name, string.Join("/", _port.Gpu), _verdict, _stage, fps,
            string.IsNullOrWhiteSpace(ResolutionBox.Text) ? null : ResolutionBox.Text.Trim(),
            issues.ToArray(), _build));

        // The window can be closed while the request is in flight; a closed window cannot
        // own a dialog or set a result.
        if (!IsLoaded || !_sending) return;
        _sending = false;
        CancelButton.IsEnabled = true;

        if (answer.Ok)
        {
            MessageBox.Show(this, answer.Message, "ViceLauncher", MessageBoxButton.OK, MessageBoxImage.Information);
            DialogResult = true;
            Close();
            return;
        }

        SendButton.IsEnabled = true;
        SendButton.Content = "Send review";
        Show(answer.Message);
    }

    private void Show(string message)
    {
        Message.Text = message;
        Message.Visibility = Visibility.Visible;
    }

    private void Cancel_Click(object sender, RoutedEventArgs e)
    {
        if (_sending) return;
        Close();
    }
}
