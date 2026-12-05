using System;
using System.Collections.ObjectModel;
using System.Threading.Tasks;
using System.Windows;

namespace ViceLauncher;

/// <summary>The install-all queue, on screen while it runs: order, pause, skip, stop.</summary>
public partial class InstallQueueWindow : Window
{
    private readonly ObservableCollection<PortRow> _items;

    public InstallQueueWindow(ObservableCollection<PortRow> items)
    {
        InitializeComponent();
        SourceInitialized += (_, _) => WindowChrome.Apply(this);
        _items = items;
        QueueList.ItemsSource = items;
        if (items.Count > 0) QueueList.SelectedIndex = 0;
        Closed += (_, _) => Stopped = true;
    }

    public bool Paused { get; private set; }
    public bool Stopped { get; private set; }

    /// <summary>The port the queue is installing right now, for the window's own label.</summary>
    public void SetCurrent(PortRow? row)
    {
        CurrentText.Text = row is null
            ? "Nothing left in the queue."
            : $"Installing {row.Effort.Name}. {_items.Count - 1} more after it.";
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
