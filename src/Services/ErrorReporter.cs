using System;
using System.Diagnostics;
using System.Text;
using ViceLauncher.Model;

namespace ViceLauncher.Services;

/// <summary>Builds a prefilled GitHub issue from a build or launch failure, with local paths removed.</summary>
public static class ErrorReporter
{
    public static string Title(string stage, string portName) => $"{stage}: {portName}";

    public static string Body(string stage, Effort effort, string error, string logTail, Settings settings, Rig rig)
    {
        var sb = new StringBuilder();
        sb.AppendLine("**What happened**");
        sb.AppendLine($"{stage} for **{effort.Name}** (`{effort.Repo}`).");
        sb.AppendLine();
        sb.AppendLine("**Error**");
        sb.AppendLine("```");
        sb.AppendLine(Sanitize(error, effort, settings).Trim());
        sb.AppendLine("```");
        sb.AppendLine();
        sb.AppendLine("**App**");
        sb.AppendLine($"- ViceLauncher {AppUpdater.Current.ToString(3)}");
        sb.AppendLine($"- {rig.Os} · {rig.GpuName} ({rig.VramGb} GB) · {rig.Cpu} · {rig.RamGb} GB RAM");
        sb.AppendLine();

        if (!string.IsNullOrWhiteSpace(logTail))
        {
            sb.AppendLine("**Log (last lines)**");
            sb.AppendLine("```");
            sb.AppendLine(Sanitize(logTail, effort, settings).TrimEnd());
            sb.AppendLine("```");
            sb.AppendLine();
        }

        sb.AppendLine("_Paths were replaced with placeholders before this page opened. Remove anything else you do not want public, then submit._");
        return sb.ToString();
    }

    public static string Sanitize(string text, Effort? effort, Settings settings)
    {
        if (string.IsNullOrEmpty(text)) return "";

        var result = text;

        if (effort is not null)
            result = Replace(result, PathService.PortDir(settings, effort.Id), "<port folder>");

        result = Replace(result, PathService.Workspace(settings), "<ports folder>");

        if (!string.IsNullOrWhiteSpace(settings.GameFolder))
            result = Replace(result, settings.GameFolder!, "<game folder>");

        result = Replace(result, PathService.LocalRoot, "%LOCALAPPDATA%\\ViceLauncher");

        var profile = Environment.GetFolderPath(Environment.SpecialFolder.UserProfile);
        if (!string.IsNullOrWhiteSpace(profile)) result = Replace(result, profile, "%USERPROFILE%");

        return result;
    }

    public static string IssueUrl(string title, string body)
    {
        var trimmed = body.Length > 2200 ? body[..2200] + "\n…(truncated)" : body;
        return $"https://github.com/{AppUpdater.Repo}/issues/new"
               + $"?title={Uri.EscapeDataString(title)}"
               + $"&body={Uri.EscapeDataString(trimmed)}"
               + "&labels=bug";
    }

    public static void OpenIssue(string title, string body) =>
        Process.Start(new ProcessStartInfo(IssueUrl(title, body)) { UseShellExecute = true });

    /// <summary>
    /// The launcher's port-crash form, prefilled by field id. A port failure is still filed here
    /// sometimes, and arriving with the exit code and the log already in the form is the difference
    /// between a usable report and "No response" in both fields.
    /// </summary>
    public static string PortCrashUrl(Effort effort, int exitCode, string log, Settings settings, Rig rig)
    {
        var tail = Sanitize(FailureClassifier.Tail(log, 60), effort, settings);
        if (tail.Length > 3000)
        {
            // Keep the end: the crash or error line is the newest one, not the oldest.
            tail = tail[^3000..];
            var newline = tail.IndexOf('\n');
            if (newline >= 0 && newline < 200) tail = tail[(newline + 1)..];
        }

        var system = Sanitize($"{rig.Os} · {rig.GpuName} ({rig.VramGb} GB) · {rig.Cpu} · {rig.RamGb} GB RAM",
            effort, settings);
        var code = $"{exitCode} (0x{unchecked((uint)exitCode):X8})";

        return "https://github.com/LuckyHead11/ViceLauncher/issues/new?template=port-crash.yml"
               + "&port=" + Uri.EscapeDataString(effort.Name)
               + "&code=" + Uri.EscapeDataString(code)
               + "&log=" + Uri.EscapeDataString(tail)
               + "&system=" + Uri.EscapeDataString(system);
    }

    private static string Replace(string text, string value, string placeholder) =>
        string.IsNullOrWhiteSpace(value)
            ? text
            : text.Replace(value, placeholder, StringComparison.OrdinalIgnoreCase);
}
