using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Runtime.InteropServices;
using System.Text.RegularExpressions;
using System.Threading;
using ViceLauncher.Model;

namespace ViceLauncher.Services;

public sealed record LinkResult(int Linked, int Copied, int Total, int Skipped);

public static class Hardlinker
{
    [DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true, EntryPoint = "CreateHardLinkW")]
    private static extern bool CreateHardLinkW(string newLink, string existing, IntPtr security);

    /// <summary>
    /// Folders and files Windows protects. A game tree that sits at a drive root also contains
    /// Config.Msi, System Volume Information and the page file, and walking into them throws.
    /// </summary>
    private static readonly string[] Protected =
    {
        "Config.Msi", "System Volume Information", "$RECYCLE.BIN",
        "pagefile.sys", "hiberfil.sys", "swapfile.sys", "DumpStack.log.tmp"
    };

    private static bool IsProtected(string path) =>
        Protected.Contains(Path.GetFileName(path), StringComparer.OrdinalIgnoreCase);

    /// <summary>Every file under root, skipping folders this user cannot read instead of throwing.</summary>
    public static List<string> AllFiles(string root)
    {
        var files = new List<string>();
        var pending = new Stack<string>();
        pending.Push(root);

        while (pending.Count > 0)
        {
            var dir = pending.Pop();

            try
            {
                foreach (var file in Directory.GetFiles(dir))
                    if (!IsProtected(file)) files.Add(file);
            }
            catch
            {
                // an unreadable folder is not part of the game we can link
            }

            try
            {
                foreach (var sub in Directory.GetDirectories(dir))
                    if (!IsProtected(sub)) pending.Push(sub);
            }
            catch
            {
                // same: skip it rather than abort the install
            }
        }

        return files;
    }

    public static LinkResult Link(string srcRoot, string dstRoot, IReadOnlyList<string> copyGlobs,
                                  IProgress<int>? progress, CancellationToken ct)
    {
        var srcPath = Path.GetFullPath(srcRoot);
        var dstPath = Path.GetFullPath(dstRoot);
        if (!string.Equals(Path.GetPathRoot(srcPath), Path.GetPathRoot(dstPath), StringComparison.OrdinalIgnoreCase))
            throw new InvalidOperationException(
                $"The workspace has to sit on the game's volume ({Path.GetPathRoot(srcPath)}), not {Path.GetPathRoot(dstPath)}.");

        var files = AllFiles(srcPath);
        var linked = 0;
        var copied = 0;
        var skipped = 0;
        var done = 0;

        foreach (var src in files)
        {
            ct.ThrowIfCancellationRequested();
            var rel = Path.GetRelativePath(srcPath, src);
            var dst = Path.Combine(dstRoot, rel);

            try
            {
                Directory.CreateDirectory(Path.GetDirectoryName(dst)!);

                if (File.Exists(dst))
                {
                    done++;
                    continue;
                }

                var copy = copyGlobs.Any(g => GlobMatch(rel, g));
                if (!copy && CreateHardLinkW(dst, src, IntPtr.Zero)) linked++;
                else
                {
                    File.Copy(src, dst, false);
                    copied++;
                }
            }
            catch (Exception ex) when (ex is IOException or UnauthorizedAccessException or System.Security.SecurityException)
            {
                // A file we cannot read is not a reason to lose the whole install; a file that
                // already exists is a resumed run, not a skip.
                if (!File.Exists(dst)) skipped++;
            }

            done++;
            if (done % 20 == 0) progress?.Report(done);
        }

        progress?.Report(done);
        return new LinkResult(linked, copied, files.Count, skipped);
    }

    public static List<FileStamp> Snapshot(string dir)
    {
        var list = new List<FileStamp>();
        if (!Directory.Exists(dir)) return list;

        foreach (var f in AllFiles(dir))
        {
            try
            {
                var info = new FileInfo(f);
                list.Add(new FileStamp
                {
                    Rel = Path.GetRelativePath(dir, f),
                    Size = info.Length,
                    Mtime = info.LastWriteTimeUtc.Ticks
                });
            }
            catch
            {
                // vanished between the walk and the stat
            }
        }

        return list;
    }

    public static List<string> Verify(string dir, List<FileStamp> snapshot)
    {
        var changed = new List<string>();
        foreach (var stamp in snapshot)
        {
            var path = Path.Combine(dir, stamp.Rel);
            var info = new FileInfo(path);
            if (!info.Exists || info.Length != stamp.Size ||
                Math.Abs(info.LastWriteTimeUtc.Ticks - stamp.Mtime) > TimeSpan.FromSeconds(2).Ticks)
                changed.Add(stamp.Rel);
        }
        return changed;
    }

    public static bool GlobMatch(string relPath, string pattern)
    {
        // A pattern may hold several alternatives separated by '|' (e.g. a renamed release asset).
        var rel = relPath.Replace('\\', '/');
        foreach (var alternative in (pattern ?? "").Split('|'))
        {
            var pat = alternative.Replace('\\', '/');
            if (pat.Length == 0) continue;

            if (pat.EndsWith("/**"))
            {
                if (rel.StartsWith(pat[..^3] + "/", StringComparison.OrdinalIgnoreCase)) return true;
                continue;
            }

            var rx = "^" + Regex.Escape(pat)
                .Replace(@"\*\*", ".*")
                .Replace(@"\*", @"[^/]*")
                .Replace(@"\?", ".") + "$";

            if (Regex.IsMatch(rel, rx, RegexOptions.IgnoreCase)
                || Regex.IsMatch(Path.GetFileName(rel), rx, RegexOptions.IgnoreCase))
                return true;
        }
        return false;
    }
}
