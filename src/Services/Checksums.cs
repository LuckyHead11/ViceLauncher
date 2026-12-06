using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.Linq;
using System.Security.Cryptography;
using System.Threading;
using ViceLauncher.Model;

namespace ViceLauncher.Services;

public enum ScanResult
{
    Clean,
    Infected,
    NotAvailable,
    Failed
}

/// <summary>Checksums and file checks: the small things that catch a tampered download early.</summary>
public static class Checksums
{
    public static string Sha256(string path)
    {
        using var stream = File.OpenRead(path);
        using var sha = SHA256.Create();
        return Convert.ToHexString(sha.ComputeHash(stream));
    }

    /// <summary>Accepts "sha256:HEX" (GitHub's asset digest) or a bare hex string.</summary>
    public static bool Matches(string path, string? digest)
    {
        if (string.IsNullOrWhiteSpace(digest)) return true;

        var expected = digest.StartsWith("sha256:", StringComparison.OrdinalIgnoreCase) ? digest[7..] : digest;
        if (expected.Length != 64) return false;

        try
        {
            return Sha256(path).Equals(expected, StringComparison.OrdinalIgnoreCase);
        }
        catch
        {
            return false;
        }
    }

    public static (ScanResult Result, string Text) DefenderScan(string path, CancellationToken ct)
    {
        var tool = FindMpCmdRun();
        if (tool is null)
            return (ScanResult.NotAvailable,
                "Windows Defender is not installed here, so the file could not be scanned.");

        try
        {
            var psi = new ProcessStartInfo(tool,
                "-Scan -ScanType 3 -File \"" + path + "\" -DisableRemediation")
            {
                UseShellExecute = false,
                CreateNoWindow = true,
                RedirectStandardOutput = true,
                RedirectStandardError = true
            };

            using var process = Process.Start(psi);
            if (process is null) return (ScanResult.Failed, "Windows Defender could not be started.");

            // Drain both pipes: a chatty scan can fill them and block until the timeout.
            var output = process.StandardOutput.ReadToEndAsync();
            var errors = process.StandardError.ReadToEndAsync();
            var deadline = DateTime.UtcNow.AddMinutes(2);

            while (!process.HasExited)
            {
                ct.ThrowIfCancellationRequested();

                if (DateTime.UtcNow > deadline)
                {
                    try { process.Kill(true); } catch { }
                    return (ScanResult.Failed, "The Defender scan took too long and was stopped.");
                }

                process.WaitForExit(250);
            }

            _ = output;
            _ = errors;

            return process.ExitCode switch
            {
                0 => (ScanResult.Clean, "Windows Defender found nothing."),
                2 => (ScanResult.Infected, "Windows Defender reports a threat in this file."),
                _ => (ScanResult.NotAvailable,
                    "Windows Defender could not scan this file (code " + process.ExitCode + ").")
            };
        }
        catch (OperationCanceledException)
        {
            throw;
        }
        catch (Exception ex)
        {
            return (ScanResult.Failed, ex.Message);
        }
    }

    private static string? FindMpCmdRun()
    {
        var direct = Path.Combine(
            Environment.GetFolderPath(Environment.SpecialFolder.ProgramFiles),
            "Windows Defender", "MpCmdRun.exe");
        if (File.Exists(direct)) return direct;

        var platform = Path.Combine(
            Environment.GetFolderPath(Environment.SpecialFolder.CommonApplicationData),
            "Microsoft", "Windows Defender", "Platform");

        try
        {
            return Directory.EnumerateDirectories(platform)
                .OrderByDescending(d => Version.TryParse(Path.GetFileName(d), out var v) ? v : new Version(0, 0))
                .Select(d => Path.Combine(d, "MpCmdRun.exe"))
                .FirstOrDefault(File.Exists);
        }
        catch
        {
            return null;
        }
    }

    /// <summary>Plain-language checks of the game folder a port was installed against.</summary>
    public static List<string> CheckGameFolder(Settings settings, PortState state, GameFolderScan? scan)
    {
        var warnings = new List<string>();
        var folder = settings.GameFolder;

        if (string.IsNullOrWhiteSpace(folder) || !Directory.Exists(folder))
        {
            warnings.Add("The game folder is not set, or no longer exists.");
            return warnings;
        }

        if (!string.IsNullOrWhiteSpace(state.GameRoot) &&
            !Path.GetFullPath(state.GameRoot!).Equals(Path.GetFullPath(folder!),
                StringComparison.OrdinalIgnoreCase))
        {
            warnings.Add("This port was installed against a different game folder: " + state.GameRoot);
        }

        if (scan is null)
        {
            warnings.Add("The game folder has not been scanned yet; press Check files again in a moment.");
            return warnings;
        }

        if (!scan.LooksLikeGame)
            warnings.Add("No GTA VI files were found in the game folder — it points at the wrong place.");

        if (scan.FileCount == 0)
            warnings.Add("The game folder is empty.");

        if (state.Snapshot.Count > 0 && scan.FileCount != state.Snapshot.Count)
            warnings.Add($"The game folder has {scan.FileCount} files now; the install linked {state.Snapshot.Count}. " +
                         "A game update or a moved file would explain this.");

        return warnings;
    }
}
