using System;
using System.Collections.Generic;
using System.Linq;

namespace ViceLauncher.Services;

public enum ActivityState
{
    Running,
    Done,
    Failed,
    Cancelled
}

/// <summary>One snapshot of a background task, safe to read from the UI thread.</summary>
public sealed record ActivityItem(
    int Id, string Title, string Detail, double? Percent, ActivityState State,
    DateTime StartedAt, DateTime? EndedAt);

public sealed class ActivityHandle
{
    public int Id { get; }
    internal ActivityHandle(int id) => Id = id;
}

/// <summary>
/// The app-wide list of running work. Every install, update, uninstall, mod change and check
/// reports here, so two tasks running together (a port install and a mod install) both appear
/// in the task bar with their own detail.
/// </summary>
public sealed class ActivityCenter
{
    public static ActivityCenter Shared { get; } = new();

    /// <summary>The panel always keeps one main overall bar, including for a single task.</summary>
    public static bool ShowOverall(int visibleTasks) => visibleTasks > 0;

    /// <summary>Header: the running task's title for one task, or how many tasks are running.</summary>
    public static string Summary(int activeTasks, string? title = null) =>
        activeTasks == 1 && !string.IsNullOrWhiteSpace(title)
            ? title!.Trim().ToUpperInvariant()
            : activeTasks == 1 ? "1 TASK RUNNING" : $"{Math.Max(0, activeTasks)} TASKS RUNNING";

    /// <summary>Current step and percentage for the single running task.</summary>
    public static string Progress(ActivityItem task)
    {
        var position = task.Percent is null ? "Working…" : $"{task.Percent:0}%";
        var detail = (task.Detail ?? "").Trim();
        return detail.Length > 0 ? detail + " · " + position : position;
    }

    private sealed class Entry
    {
        public int Id;
        public string Title = "";
        public string Detail = "";
        public double? Percent;
        public ActivityState State = ActivityState.Running;
        public DateTime StartedAt;
        public DateTime? EndedAt;
    }

    private readonly object _lock = new();
    private readonly List<Entry> _entries = new();
    private int _nextId;

    public event Action? Changed;

    public ActivityHandle Start(string title, string detail = "Starting…")
    {
        var entry = new Entry
        {
            Title = title ?? "",
            Detail = detail ?? "",
            StartedAt = DateTime.UtcNow
        };
        lock (_lock)
        {
            entry.Id = ++_nextId;
            _entries.Add(entry);
        }
        Notify();
        return new ActivityHandle(entry.Id);
    }

    public void Update(ActivityHandle? handle, double? percent, string detail)
    {
        if (handle is null) return;
        lock (_lock)
        {
            var entry = Find(handle.Id);
            if (entry is null || entry.State != ActivityState.Running) return;
            entry.Percent = percent;
            if (!string.IsNullOrWhiteSpace(detail)) entry.Detail = detail;
        }
        Notify();
    }

    public void Complete(ActivityHandle? handle, string? detail = null) =>
        Finish(handle, ActivityState.Done, detail);

    public void Fail(ActivityHandle? handle, string? detail = null) =>
        Finish(handle, ActivityState.Failed, detail);

    public void Cancel(ActivityHandle? handle, string? detail = null) =>
        Finish(handle, ActivityState.Cancelled, detail);

    private void Finish(ActivityHandle? handle, ActivityState state, string? detail)
    {
        if (handle is null) return;
        lock (_lock)
        {
            var entry = Find(handle.Id);
            if (entry is null || entry.State != ActivityState.Running) return;
            entry.State = state;
            if (!string.IsNullOrWhiteSpace(detail)) entry.Detail = detail!;
            if (state == ActivityState.Done) entry.Percent = 100;
            entry.EndedAt = DateTime.UtcNow;
        }
        Notify();
    }

    /// <summary>Running tasks plus recently finished ones (so Done/Failed stays readable briefly).</summary>
    public IReadOnlyList<ActivityItem> Snapshot(double keepFinishedSeconds = 4.0)
    {
        var cutoff = DateTime.UtcNow.AddSeconds(-Math.Max(0, keepFinishedSeconds));
        lock (_lock)
        {
            _entries.RemoveAll(e => e.State != ActivityState.Running && (e.EndedAt ?? e.StartedAt) < cutoff);
            return _entries.Select(e => new ActivityItem(
                e.Id, e.Title, e.Detail, e.Percent, e.State, e.StartedAt, e.EndedAt)).ToList();
        }
    }

    private Entry? Find(int id)
    {
        foreach (var entry in _entries)
            if (entry.Id == id) return entry;
        return null;
    }

    private void Notify()
    {
        try { Changed?.Invoke(); }
        catch
        {
            // A listener that fails must not break the work reporting progress.
        }
    }
}
