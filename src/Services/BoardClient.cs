using System;
using System.Collections.Generic;
using System.Linq;
using System.Net.Http;
using System.Text;
using System.Text.Json;
using System.Threading;
using System.Threading.Tasks;
using ViceLauncher.Model;

namespace ViceLauncher.Services;

/// <summary>
/// The board: a heartbeat now and then while sharing is on, and a review when someone asks for one.
/// Nothing here blocks the launcher or raises a dialog. A board that is down is a board that is
/// down, and the launcher carries on as if it had never heard of it.
/// </summary>
public static partial class BoardClient
{
    public const string DefaultUrl = "https://vice.kirbybirdies.com";
    /// <summary>Where the Vice Board is published. The API is separate, and stays on DefaultUrl.</summary>
    public const string Website = "https://luckyhead11.github.io/ViceLauncher/";

    /// <summary>Idle heartbeats are five minutes apart; while a port runs, one a minute.</summary>
    private static readonly TimeSpan Idle = TimeSpan.FromMinutes(5);
    private static readonly TimeSpan Playing = TimeSpan.FromSeconds(60);

    private static readonly HttpClient Http = new() { Timeout = TimeSpan.FromSeconds(15) };
    private static readonly JsonSerializerOptions Json = new() { PropertyNamingPolicy = JsonNamingPolicy.CamelCase };
    private static readonly object Gate = new();

    private static Timer? _timer;
    private static Settings? _settings;
    private static DateTime _sent = DateTime.MinValue;
    private static string? _portId;
    private static string? _portName;
    private static string? _portGpu;
    private static long _playtime;
    private static Rig? _rig;
    private static string? _rigAdapter;

    public static string Version =>
        (typeof(BoardClient).Assembly.GetName().Version ?? new Version(1, 2, 0)).ToString(3);

    public static string BaseUrl(Settings s) =>
        string.IsNullOrWhiteSpace(s.BoardUrl) ? DefaultUrl : s.BoardUrl!.TrimEnd('/');

    /// <summary>The random id this install is counted by. Made once, never derived from the machine.</summary>
    public static string InstallId(Settings s)
    {
        if (!string.IsNullOrWhiteSpace(s.InstallId)) return s.InstallId!;
        s.InstallId = Guid.NewGuid().ToString();
        PortStore.SaveSettings(s);
        return s.InstallId!;
    }

    public static void Start(Settings s)
    {
        lock (Gate)
        {
            _settings = s;
            if (_timer is not null) return;
            _timer = new Timer(_ => Tick(), null, TimeSpan.FromSeconds(3), TimeSpan.FromSeconds(15));
        }
    }

    /// <summary>Names the port that is running, or clears it when it stops.</summary>
    public static void SetPlaying(string? id, string? name, string? gpu, long playtime = 0)
    {
        lock (Gate)
        {
            _portId = id;
            _portName = name;
            _portGpu = gpu;
            _playtime = playtime;
            // Starting or stopping a port should show up now, not at the next idle tick.
            _sent = DateTime.MinValue;
        }
    }

    /// <summary>
    /// One heartbeat with the finished session's total, so the board's total hours include it.
    /// Called as a port exits; the next regular heartbeat carries no port and no playtime.
    /// </summary>
    public static void ReportPlaytime(Settings s, string id, string name, string? gpu, long seconds,
                                      long runSeconds = 0)
    {
        if (s.ShareData != true) return;
        _ = SendAsync(s, id, name, gpu, Math.Max(0, seconds), CancellationToken.None,
                      Math.Max(0, runSeconds));
    }

    private static async void Tick()
    {
        try
        {
            Settings? s;
            string? port, name, gpu;
            long playtime;
            lock (Gate)
            {
                s = _settings;
                port = _portId;
                name = _portName;
                gpu = _portGpu;
                playtime = _playtime;
            }

            if (s is null || s.ShareData != true) return;

            var wait = port is null ? Idle : Playing;
            if (DateTime.UtcNow - _sent < wait) return;
            _sent = DateTime.UtcNow;

            await SendAsync(s, port, name, gpu, playtime, CancellationToken.None);
        }
        catch (Exception ex)
        {
            DebugLog.Write("board", "heartbeat failed: " + ex.Message);
        }
    }

    private static async Task SendAsync(Settings s, string? port, string? name, string? gpu, long playtime,
                                        CancellationToken ct, long runSeconds = 0)
    {
        // Every sharing launcher reports its machine, not only the ones that leave a review, so the
        // board's hardware page counts all of them. Detected once per adapter choice.
        if (_rig is null || !string.Equals(_rigAdapter, s.GpuAdapter, StringComparison.Ordinal))
        {
            _rig = SystemInfo.Detect(s.GpuAdapter);
            _rigAdapter = s.GpuAdapter;
        }

        var body = new Dictionary<string, object?>
        {
            ["install"] = InstallId(s),
            ["version"] = Version,
            ["os"] = "windows",
            ["deck"] = SystemInfo.IsSteamDeck(),
            ["cpu"] = _rig.Cpu,
            ["ram_gb"] = _rig.RamGb,
            ["pc_gpu"] = _rig.GpuName
        };
        if (!string.IsNullOrWhiteSpace(port))
        {
            body["port"] = port;
            body["name"] = name;
            body["gpu"] = gpu;
            body["playtime"] = Math.Max(0, playtime);
            if (runSeconds > 0) body["run_seconds"] = Math.Min(runSeconds, 86400);
            // A runner the launcher does not ship: counted, but never listed with the real ports.
            if (RunnerCatalog.IsUserEntry(port)) body["custom"] = true;
        }

        using var content = new StringContent(JsonSerializer.Serialize(body, Json), Encoding.UTF8, "application/json");
        using var res = await Http.PostAsync(BaseUrl(s) + "/api/heartbeat", content, ct);
        if (!res.IsSuccessStatusCode)
            DebugLog.Write("board", $"heartbeat answered {(int)res.StatusCode}");
    }

    /// <summary>What the board knows about one port right now.</summary>
    public sealed record PortCounts(int Playing, int Online, int Reviews, double? Verdict);

    public static async Task<PortCounts?> CountsAsync(Settings s, string portId, CancellationToken ct = default)
    {
        try
        {
            using var res = await Http.GetAsync(BaseUrl(s) + "/api/board", ct);
            if (!res.IsSuccessStatusCode) return null;

            using var doc = JsonDocument.Parse(await res.Content.ReadAsStringAsync(ct));
            if (!doc.RootElement.TryGetProperty("ports", out var ports)) return null;

            foreach (var port in ports.EnumerateArray())
            {
                if (!port.TryGetProperty("id", out var id) || id.GetString() != portId) continue;
                var verdict = port.TryGetProperty("verdict", out var v) && v.ValueKind == JsonValueKind.Number
                    ? (double?)v.GetDouble()
                    : null;
                return new PortCounts(
                    port.GetProperty("playing").GetInt32(),
                    port.GetProperty("online").GetInt32(),
                    port.GetProperty("reviews").GetInt32(),
                    verdict);
            }
        }
        catch (Exception ex)
        {
            DebugLog.Write("board", "counts failed: " + ex.Message);
        }
        return null;
    }

    public sealed record ReviewRequest(
        string Port, string? Name, string? Gpu, int Verdict, string? Reached, int? Fps,
        string? Resolution, string[] Issues, string? Build);

    public sealed record ReviewAnswer(bool Ok, string Message, DateTime? NextAllowed);

    /// <summary>Sends one review. The answer is meant for the window that asked, so it says what happened.</summary>
    public static async Task<ReviewAnswer> ReviewAsync(Settings s, ReviewRequest request, CancellationToken ct = default)
    {
        var rig = SystemInfo.Detect(s.GpuAdapter);
        var body = new Dictionary<string, object?>
        {
            ["install"] = InstallId(s),
            ["port"] = request.Port,
            ["verdict"] = request.Verdict,
            ["reached"] = request.Reached,
            ["fps"] = request.Fps,
            ["resolution"] = request.Resolution,
            ["issues"] = string.Join(",", request.Issues),
            ["cpu"] = rig.Cpu,
            ["ram_gb"] = rig.RamGb,
            ["gpu"] = rig.GpuName,
            ["os"] = "windows",
            ["version"] = Version,
            ["build"] = request.Build
        };

        try
        {
            using var content = new StringContent(JsonSerializer.Serialize(body, Json), Encoding.UTF8, "application/json");
            using var res = await Http.PostAsync(BaseUrl(s) + "/api/review", content, ct);
            var text = await res.Content.ReadAsStringAsync(ct);
            var next = NextAllowed(text);

            if (res.IsSuccessStatusCode) return new ReviewAnswer(true, "Sent. It is on the board.", next);
            if ((int)res.StatusCode == 409)
                return new ReviewAnswer(false,
                    next is { } when2
                        ? $"This port was already reviewed today. The next one opens {when2.ToLocalTime():ddd HH:mm}."
                        : "This port was already reviewed today.", next);
            if ((int)res.StatusCode == 422)
                return new ReviewAnswer(false, ServerSays(text) ?? "The board has not seen this port yet. Run it once, then try again.", null);

            DebugLog.Write("board", $"review answered {(int)res.StatusCode}: {text}");
            return new ReviewAnswer(false, $"The board refused the review ({(int)res.StatusCode}).", null);
        }
        catch (Exception ex)
        {
            DebugLog.Write("board", "review failed: " + ex.Message);
            return new ReviewAnswer(false, "The board could not be reached, so nothing was sent.", null);
        }
    }

    /// <summary>A port report is anonymous only: the anonymous share switch has to be on.</summary>
    public static bool CanShare(Settings s) => s.ShareData == true;

    /// <summary>One screenshot chosen for a share, and how far into the session it was taken.</summary>
    public readonly record struct SessionShot(string Path, double At);

    /// <summary>Sends one session report to the board with up to five chosen screenshots.</summary>
    public static async Task<ReviewAnswer> ShareSessionAsync(Settings s, SessionReport report,
        IReadOnlyList<SessionShot> shots)
    {
        // The one rule with no exception: a port report exists only anonymously. No setting and no
        // screenshot travels while sharing is off.
        if (!CanShare(s))
            return new ReviewAnswer(false,
                "Port reports are anonymous only. Turn on anonymous sharing in Settings, then share again.",
                null);

        var chosen = new List<object>();
        foreach (var shot in shots.Take(SessionShots.UploadMax))
        {
            var image = await Task.Run(() => EncodeShot(shot.Path));
            if (image is not null)
                chosen.Add(new { at = Math.Round(Math.Max(0, shot.At), 1), image });
        }

        var body = new
        {
            install = InstallId(s),
            id = report.Id,
            port = report.PortId,
            name = report.PortName,
            build = report.Build,
            gpu = report.Gpu,
            machine = report.Machine,
            os = "windows",
            started = report.Started.ToUnixTimeSeconds(),
            seconds = Math.Round(report.Seconds, 1),
            measured = Math.Round(report.MeasuredSeconds, 1),
            whole = report.WholeSession,
            avg = report.AvgFps,
            median = report.MedianFps,
            low5 = report.Low5Fps,
            low1 = report.Low1Fps,
            frames = report.Frames,
            peak_working_set = report.PeakWorkingSet,
            peak_ram = Math.Round(report.PeakRamPercent, 1),
            peak_vram = Math.Round(report.PeakVramGb, 2),
            avg_cpu = Math.Round(report.AvgCpuPercent, 1),
            bands = report.Bands.Select(b => new { label = b.Label, seconds = b.Seconds, percent = b.Percent }),
            samples = report.Samples.Select(x => new { t = Math.Round(x.At, 1), fps = Math.Round(x.Fps, 1) }),
            notes = report.BuildNotes,
            version = Version,
            screenshots = chosen
        };

        try
        {
            // A launcher that just turned sharing on has not checked in yet; the board needs that
            // row before it accepts a report from it. The port row too, if the periodic beat has
            // not run since the port was last played.
            await SendAsync(s, report.PortId, report.PortName, report.Gpu, 0, CancellationToken.None);
            using var content = new StringContent(JsonSerializer.Serialize(body, Json),
                System.Text.Encoding.UTF8, "application/json");
            using var res = await Http.PostAsync(BaseUrl(s) + "/api/session", content);
            var text = await res.Content.ReadAsStringAsync();
            if (res.IsSuccessStatusCode)
                return new ReviewAnswer(true, chosen.Count == 0
                    ? "Shared. It is on the Vice Board's Sessions page."
                    : $"Shared with {chosen.Count} screenshot{(chosen.Count == 1 ? "" : "s")}. " +
                      "It is on the Vice Board's Sessions page.", null);
            if ((int)res.StatusCode == 413)
                return new ReviewAnswer(false, chosen.Count == 0
                    ? "The board refused the report as too large. Try again in a moment, or update ViceLauncher."
                    : "The board refused the report as too large. Try sharing fewer screenshots.", null);
            return new ReviewAnswer(false, ServerSays(text) ?? $"The board refused the report ({(int)res.StatusCode}).", null);
        }
        catch (Exception ex)
        {
            DebugLog.Write("board", "session share failed: " + ex.Message);
            return new ReviewAnswer(false, "The board could not be reached, so nothing was sent.", null);
        }
    }

    /// <summary>A screenshot as a compact JPEG: 1280 px wide is sharp on the board and quick to send.</summary>
    private static string? EncodeShot(string path)
    {
        try
        {
            if (string.IsNullOrWhiteSpace(path) || !System.IO.File.Exists(path)) return null;
            using var source = new System.Drawing.Bitmap(path);
            var scale = Math.Min(1.0, 1280.0 / Math.Max(1, source.Width));
            using var target = scale < 1
                ? new System.Drawing.Bitmap(source, (int)(source.Width * scale), (int)(source.Height * scale))
                : new System.Drawing.Bitmap(source);
            using var buffer = new System.IO.MemoryStream();
            var jpeg = System.Drawing.Imaging.ImageCodecInfo.GetImageEncoders()
                .First(codec => codec.FormatID == System.Drawing.Imaging.ImageFormat.Jpeg.Guid);
            using var options = new System.Drawing.Imaging.EncoderParameters(1);
            options.Param[0] = new System.Drawing.Imaging.EncoderParameter(
                System.Drawing.Imaging.Encoder.Quality, 88L);
            target.Save(buffer, jpeg, options);
            if (buffer.Length > 3 * 1024 * 1024) return null;
            return Convert.ToBase64String(buffer.ToArray());
        }
        catch
        {
            return null;
        }
    }

    /// <summary>The server's own sentence for a refusal, when it sent one.</summary>
    private static string? ServerSays(string text)
    {
        try
        {
            using var doc = JsonDocument.Parse(text);
            if (doc.RootElement.TryGetProperty("error", out var value) && value.ValueKind == JsonValueKind.String)
                return value.GetString();
        }
        catch (JsonException) { }
        return null;
    }

    private static DateTime? NextAllowed(string text)
    {
        try
        {
            using var doc = JsonDocument.Parse(text);
            if (doc.RootElement.TryGetProperty("next_allowed", out var value) && value.TryGetInt64(out var epoch))
                return DateTimeOffset.FromUnixTimeSeconds(epoch).UtcDateTime;
        }
        catch (JsonException) { }
        return null;
    }
}
