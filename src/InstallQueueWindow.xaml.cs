using System;
using System.Collections.ObjectModel;
using System.Threading.Tasks;
using System.Windows;
using System.Windows.Threading;
using ViceLauncher.Services;

namespace ViceLauncher;

/// <summary>The install/update queue, on screen while it runs: order, pause, skip, stop and live progress.</summary>
public partial class InstallQueueWindow : Window
{
    private readonly ObservableCollection<PortRow> _items;
    private readonly string _verb;
    private readonly DispatcherTimer _timer = new() { Interval = TimeSpan.FromMilliseconds(120) };
    private PortRow? _current;
    private string _baseText = "";

    public InstallQueueWindow(ObservableCollection<PortRow> items, string verb = "Install")
    {
        InitializeComponent();
        SourceInitialized += (_, _) => WindowChrome.Apply(this);
        _items = items;
        _verb = verb;
        Title = verb + " queue";
        QueueTitle.Text = verb + " queue";
        QueueList.ItemsSource = items;
        if (items.Count > 0) QueueList.SelectedIndex = 0;
        _timer.Tick += (_, _) => RefreshActivity();
        _timer.Start();
        Closed += (_, _) => { Stopped = true; _timer.Stop(); };
    }

    public bool Paused { get; private set; }
    public bool Stopped { get; private set; }

    /// <summary>The port the queue is installing right now, for the window's own label.</summary>
    public void SetCurrent(PortRow? row)
    {
        _current = row;
        _baseText = row is null
            ? "Nothing left in the queue."
            : $"{_verb}ing {row.Effort.Name}. {_items.Count - 1} more after it.";
        RefreshActivity();
    }

    private void RefreshActivity()
    {
        ActivityItem? running = null;
        foreach (var item in ActivityCenter.Shared.Snapshot())
        {
            if (item.State != ActivityState.Running) continue;
            var stem = _verb == "Update" ? "Updating " : "Installing ";
            if (item.Title.StartsWith(stem, StringComparison.OrdinalIgnoreCase)
                && (_current is null || item.Title.Contains(_current.Effort.Name, StringComparison.OrdinalIgnoreCase)))
            {
                running = item;
                break;
            }
            // Keep the first running task as a fallback when the title does not name the port yet.
            running ??= item;
        }
        if (running is null)
        {
            CurrentText.Text = _baseText.Length > 0 ? _baseText : "Waiting for the queue…";
            QueueBar.Visibility = Visibility.Collapsed;
            return;
        }
        QueueBar.Visibility = Visibility.Visible;
        if (running.Percent is null)
        {
            QueueBar.IsIndeterminate = true;
            QueueBar.Value = 0;
        }
        else
        {
            QueueBar.IsIndeterminate = false;
            QueueBar.Value = running.Percent.Value;
        }
        CurrentText.Text = (_baseText.Length > 0 ? _baseText + "\n" : "") + running.Detail;
    }

    /// <summary>Blocks the installer while paused; returns at once when it is not.</summary>
    public async Task WaitWhilePausedAsync()
    {
        while (Paused && !Stopped) await Task.Delay(200);
    }

    private void Pause_Click(object sender, RoutedEventArgs e)
    {
        Paused = !Paused;
        PauseButton.Content = Paused ? "Resume" : "Pause";
        CurrentText.Text = Paused ? "Paused. The install in flight is not interrupted." : CurrentText.Text;
    }

    private void Skip_Click(object sender, RoutedEventArgs e) => SkipRequested?.Invoke();

    private void Stop_Click(object sender, RoutedEventArgs e)
    {
        Stopped = true;
        SkipRequested?.Invoke();
        Close();
    }

    private void Up_Click(object sender, RoutedEventArgs e) => Move(-1);
    private void Down_Click(object sender, RoutedEventArgs e) => Move(1);

    private void Move(int offset)
    {
        var index = QueueList.SelectedIndex;
        var target = index + offset;
        if (index < 0 || target < 0 || target >= _items.Count) return;
        _items.Move(index, target);
        QueueList.SelectedIndex = target;
    }

    public event Action? SkipRequested;
}
