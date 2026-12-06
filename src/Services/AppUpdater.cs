using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.Net.Http;
using System.Security.Cryptography;
using System.Text.Json;
using System.Threading;
using System.Threading.Tasks;

namespace ViceLauncher.Services;

public sealed record AppRelease(
    string Tag, string Name, string Notes,
    string AssetName, string AssetUrl, long Size,
    string? Digest, string HtmlUrl)
{
    public Version Version => Version.TryParse(Tag.TrimStart('v', 'V'), out var v) ? v : new Version(0, 0);
}

/// <summary>Checks this repository's releases and applies an update the way the installer would.</summary>
public static class AppUpdater
{
    public const string Repo = "LuckyHead11/ViceLauncher";

    public static Version Current =>
        typeof(AppUpdater).Assembly.GetName().Version ?? new Version(0, 0, 0, 0);

    public static async Task<AppRelease?> LatestAsync(CancellationToken ct)
    {
        using var http = Client();

        using var res = await http.GetAsync($"https://api.github.com/repos/{Repo}/releases/latest", ct);
        if (!res.IsSuccessStatusCode) return null;

        var json = await res.Content.ReadAsStringAsync(ct);
        using var doc = JsonDocument.Parse(json);
        var root = doc.RootElement;

        var tag = Str(root, "tag_name");
        if (tag.Length == 0) return null;

        if (!root.TryGetProperty("assets", out var assets) || assets.ValueKind != JsonValueKind.Array)
            return null;

        var candidates = new List<(string Name, string Url, long Size, string Digest)>();
        foreach (var asset in assets.EnumerateArray())
        {
            var name = Str(asset, "name");
            var url = Str(asset, "browser_download_url");
            if (name.Length == 0 || url.Length == 0) continue;
            var size = asset.TryGetProperty("size", out var s) && s.ValueKind == JsonValueKind.Number ? s.GetInt64() : 0;
            candidates.Add((name, url, size, Str(asset, "digest")));
        }

        var installer = candidates.Find(a => a.Name.EndsWith(".exe", StringComparison.OrdinalIgnoreCase)
                                             && a.Name.Contains("Setup", StringComparison.OrdinalIgnoreCase));
        if (installer.Name is null)
            installer = candidates.Find(a => a.Name.EndsWith(".exe", StringComparison.OrdinalIgnoreCase));
        if (installer.Name is null) return null;

        var release = new AppRelease(
            tag, Str(root, "name"), Str(root, "body"),
            installer.Name, installer.Url, installer.Size,
            installer.Digest.Length > 0 ? installer.Digest : null,
            Str(root, "html_url"));

        return release.Version > Current ? release : null;
    }

    public static async Task<string> DownloadAsync(AppRelease release, IProgress<double>? progress, CancellationToken ct)
    {
        var dir = Path.Combine(Path.GetTempPath(), "ViceLauncher-update");
        Directory.CreateDirectory(dir);
        var path = Path.Combine(dir, release.AssetName);

        using var http = Client(false);
        using var res = await http.GetAsync(release.AssetUrl, HttpCompletionOption.ResponseHeadersRead, ct);
        res.EnsureSuccessStatusCode();

        var total = res.Content.Headers.ContentLength ?? release.Size;
        long read = 0;

        await using (var source = await res.Content.ReadAsStreamAsync(ct))
        await using (var target = File.Create(path))
        {
            var buffer = new byte[81920];
            while (true)
            {
                var n = await source.ReadAsync(buffer, ct);
                if (n == 0) break;
                await target.WriteAsync(buffer.AsMemory(0, n), ct);
                read += n;
                if (total > 0) progress?.Report(read * 100.0 / total);
            }
        }

        if (release.Size > 0 && new FileInfo(path).Length != release.Size)
            throw new InvalidOperationException("The download was incomplete.");
        if (release.Digest is not null && release.Digest.StartsWith("sha256:", StringComparison.OrdinalIgnoreCase))
        {
            var expected = release.Digest[7..];
            await using var stream = File.OpenRead(path);
            using var sha = SHA256.Create();
            var actual = Convert.ToHexString(await sha.ComputeHashAsync(stream, ct));
            if (!actual.Equals(expected, StringComparison.OrdinalIgnoreCase))
                throw new InvalidOperationException("The download did not match its published checksum.");
        }

        return path;
    }

    /// <summary>
    /// Runs the installer in the background, waits for it, then starts the app again. The caller
    /// shuts down, so the installer can replace files this process holds.
    /// </summary>
    public static void ApplyAndRestart(string setupPath)
    {
        var installDir = Path.Combine(
            Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData),
            "Programs", "ViceLauncher");
        var exe = Path.Combine(installDir, "ViceLauncher.exe");

        var script = Path.Combine(Path.GetDirectoryName(setupPath)!, "apply-update.cmd");
        File.WriteAllLines(script, new[]
        {
            "@echo off",
            "timeout /t 2 /nobreak >nul",
            $"start /wait \"\" \"{setupPath}\" /VERYSILENT /SUPPRESSMSGBOXES /NORESTART /CLOSEAPPLICATIONS",
            $"start \"\" \"{exe}\"",
            // The setup is ~50 MB; do not leave it in %TEMP% after a successful update.
            "timeout /t 20 /nobreak >nul",
            $"del /q \"{setupPath}\" 2>nul"
        });

        Process.Start(new ProcessStartInfo("cmd.exe", "/c \"" + script + "\"")
        {
            UseShellExecute = false,
            CreateNoWindow = true,
            WindowStyle = ProcessWindowStyle.Hidden
        });
    }

    private static HttpClient Client(bool json = true)
    {
        var client = new HttpClient { Timeout = TimeSpan.FromMinutes(5) };
        client.DefaultRequestHeaders.UserAgent.ParseAdd("ViceLauncher/" + Current.ToString(3));
        if (json) client.DefaultRequestHeaders.Accept.ParseAdd("application/vnd.github+json");
        return client;
    }

    private static string Str(JsonElement element, string name) =>
        element.TryGetProperty(name, out var value) && value.ValueKind == JsonValueKind.String
            ? value.GetString() ?? ""
            : "";
}
