using System;
using System.Collections.Generic;
using System.IO;
using System.Threading;
using System.Threading.Tasks;

namespace ViceLauncher.Services;

public sealed record DeleteProgress(int Done, int Total, string Detail);

/// <summary>Deletes a folder even when git has left read-only pack files inside it.</summary>
public static class FsUtil
{
    public static void DeleteTree(string path)
    {
        if (Directory.Exists(path))
        {
            ClearReadOnly(path);
            Directory.Delete(path, true);
        }
        else if (File.Exists(path))
        {
            File.SetAttributes(path, FileAttributes.Normal);
            File.Delete(path);
        }
    }

    /// <summary>Delete with a running file count, for the uninstall progress bar.</summary>
    public static Task DeleteTreeAsync(string path, IProgress<DeleteProgress>? progress = null,
                                       CancellationToken ct = default)
        => Task.Run(() => DeleteTreeWithProgress(path, progress, ct), ct);

    private static void DeleteTreeWithProgress(string path, IProgress<DeleteProgress>? progress, CancellationToken ct)
    {
        if (!Directory.Exists(path))
        {
            if (File.Exists(path))
            {
                File.SetAttributes(path, FileAttributes.Normal);
                File.Delete(path);
                progress?.Report(new DeleteProgress(1, 1, "Removed 1 file"));
            }
            return;
        }

        progress?.Report(new DeleteProgress(0, 0, "Counting files…"));
        var files = new List<string>();
        var dirs = new List<string>();
        try { files.AddRange(Directory.EnumerateFiles(path, "*", SearchOption.AllDirectories)); } catch { }
        try { dirs.AddRange(Directory.EnumerateDirectories(path, "*", SearchOption.AllDirectories)); } catch { }
        dirs.Sort((a, b) => b.Length.CompareTo(a.Length));

        var total = files.Count;
        var done = 0;
        var lastReport = DateTime.MinValue;
        void Report(bool force = false)
        {
            if (!force && (DateTime.UtcNow - lastReport).TotalMilliseconds < 90 && done % 32 != 0 && done != total)
                return;
            lastReport = DateTime.UtcNow;
            progress?.Report(new DeleteProgress(done, total, $"Removing files — {done} of {total}"));
        }

        Report(force: true);
        foreach (var file in files)
        {
            ct.ThrowIfCancellationRequested();
            try { File.SetAttributes(file, FileAttributes.Normal); } catch { }
            File.Delete(file);
            done++;
            Report();
        }
        foreach (var dir in dirs)
        {
            ct.ThrowIfCancellationRequested();
            try
            {
                File.SetAttributes(dir, FileAttributes.Normal);
                Directory.Delete(dir, false);
            }
            catch
            {
                // A locked or odd folder is retried by the final recursive delete below.
            }
        }
        try
        {
            File.SetAttributes(path, FileAttributes.Normal);
            Directory.Delete(path, false);
        }
        catch
        {
            Directory.Delete(path, true);
        }
        Report(force: true);
    }

    private static void ClearReadOnly(string root)
    {
        try
        {
            foreach (var file in Directory.EnumerateFiles(root, "*", SearchOption.AllDirectories))
            {
                try
                {
                    var attributes = File.GetAttributes(file);
                    if ((attributes & FileAttributes.ReadOnly) != 0)
                        File.SetAttributes(file, attributes & ~FileAttributes.ReadOnly);
                }
                catch
                {
                    // a file that cannot be cleared will make the delete fail, which the caller reports
                }
            }
        }
        catch
        {
            // an unreadable subtree is reported by Directory.Delete below
        }
    }
}
