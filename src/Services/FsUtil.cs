using System;
using System.IO;

namespace ViceLauncher.Services;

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
