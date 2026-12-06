using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.Text;
using System.Threading;
using System.Threading.Tasks;
using ViceLauncher.Model;

namespace ViceLauncher.Services;

public sealed record LaunchSpec(string Exe, string WorkDir, string Args, Dictionary<string, string> Env);

public sealed class Runner
{
    public static async Task<int> RunAsync(string exe, string workdir, string args,
                                           IDictionary<string, string>? env,
                                           Action<string> onLine, CancellationToken ct,
                                           Action<Process>? onStarted = null,
                                           string? stdin = null)
    {
        Directory.CreateDirectory(workdir);
        var (file, launchArgs) = ScriptHost(exe, args);

        var psi = new ProcessStartInfo(file, launchArgs)
        {
            WorkingDirectory = workdir,
            UseShellExecute = false,
            RedirectStandardOutput = true,
            RedirectStandardError = true,
            // Ports ask first-run questions on stdin ("Download DLSS now? [Y/n]"). With no stdin they
            // wait forever behind a prompt nobody can see, so hand them an empty one and close it.
            RedirectStandardInput = true,
            CreateNoWindow = true,
            StandardOutputEncoding = Encoding.UTF8,
            StandardErrorEncoding = Encoding.UTF8
        };

        if (env is not null)
            foreach (var kv in env) psi.Environment[kv.Key] = kv.Value;

        using var p = Process.Start(psi) ?? throw new InvalidOperationException("could not start " + exe);
        try
        {
            if (!string.IsNullOrEmpty(stdin)) p.StandardInput.WriteLine(stdin);
            p.StandardInput.Close();
        }
        catch { }
        onStarted?.Invoke(p);
        p.OutputDataReceived += (_, e) => { if (e.Data is not null) onLine(e.Data); };
        p.ErrorDataReceived += (_, e) => { if (e.Data is not null) onLine(e.Data); };
        p.BeginOutputReadLine();
        p.BeginErrorReadLine();

        try
        {
            await p.WaitForExitAsync(ct);
            p.WaitForExit(); // drain the redirected streams so the last lines reach the log
        }
        catch (OperationCanceledException)
        {
            try { p.Kill(true); } catch { }
            throw;
        }

        return p.ExitCode;
    }

    public static async Task CheckAsync(string exe, string args, CancellationToken ct)
    {
        try
        {
            var code = await RunAsync(exe, Path.GetTempPath(), args, null, _ => { }, ct);
            if (code != 0) throw new InvalidOperationException($"{exe} {args} exited with {code}.");
        }
        catch (System.ComponentModel.Win32Exception)
        {
            throw new InvalidOperationException(
                $"{exe} is not on PATH. Install it first (Rust: rustup.rs, C++ build tools: Visual Studio Installer).");
        }
    }

    public static string? RunCapture(string exe, string workdir, string args)
    {
        try
        {
            var psi = new ProcessStartInfo(exe, args)
            {
                WorkingDirectory = workdir,
                UseShellExecute = false,
                RedirectStandardOutput = true,
                RedirectStandardError = true,
                RedirectStandardInput = true,
                CreateNoWindow = true
            };
            using var p = Process.Start(psi);
            if (p is null) return null;
            try { p.StandardInput.Close(); } catch { }
            var text = (p.StandardOutput.ReadToEnd() + p.StandardError.ReadToEnd()).Trim();
            p.WaitForExit(15000);
            return p.HasExited && p.ExitCode == 0 ? text : null;
        }
        catch
        {
            return null;
        }
    }

    /// <summary>
    /// A recipe may run a project's own .cmd/.bat/.ps1 launcher (LARP ships series-s.cmd). Those are
    /// not executables to CreateProcess, so they are handed to the shell that understands them.
    /// </summary>
    public static (string File, string Args) ScriptHost(string exe, string args)
    {
        if (exe.EndsWith(".cmd", StringComparison.OrdinalIgnoreCase) ||
            exe.EndsWith(".bat", StringComparison.OrdinalIgnoreCase))
        {
            var line = "\"" + exe + "\"" + (string.IsNullOrWhiteSpace(args) ? "" : " " + args);
            return ("cmd.exe", "/c \"" + line + "\"");
        }

        if (exe.EndsWith(".ps1", StringComparison.OrdinalIgnoreCase))
        {
            var line = "-NoProfile -ExecutionPolicy Bypass -File \"" + exe + "\"" +
                       (string.IsNullOrWhiteSpace(args) ? "" : " " + args);
            return ("powershell.exe", line);
        }

        return (exe, args);
    }

    public static string Quote(string value)
    {
        if (!value.Contains(' ') && !value.Contains('"') && !value.EndsWith("\\")) return value;

        var escaped = value.Replace("\"", "\\\"");
        // A trailing backslash would escape the closing quote and swallow it.
        if (escaped.EndsWith("\\")) escaped += "\\";
        return "\"" + escaped + "\"";
    }

    public static string BuildArgs(Recipe recipe, IEnumerable<FlagOption> flags, string gameDir, string? gameExe)
    {
        // Tokens go in raw: the recipe quotes them ("play \"{game}\"") so a path with spaces is handled once, in one place.
        if (recipe.Run.Args.Contains("{gameExe}") && gameExe is null)
            throw new InvalidOperationException(
                "Could not find the game executable in the folder you selected. Check that the folder holds the Xbox install.");

        var text = recipe.Run.Args
            .Replace("{game}", gameDir)
            .Replace("{gameExe}", gameExe ?? "")
            .Replace("{port}", "");

        var parts = new List<string>();
        if (!string.IsNullOrWhiteSpace(text)) parts.Add(text.Trim());

        var envFlags = new List<FlagOption>();
        foreach (var f in flags)
        {
            if (f.Kind == FlagKind.Env)
            {
                envFlags.Add(f);
                continue;
            }

            if (!f.IsChecked) continue;
            if (!f.Key.StartsWith("-")) continue;

            if (f.Kind == FlagKind.Value && !string.IsNullOrWhiteSpace(f.Value))
                parts.Add(f.Key.Contains("{value}")
                    ? f.Key.Replace("{value}", Quote(f.Value!))
                    : f.Key + " " + Quote(f.Value!));
            else if (f.Kind == FlagKind.Switch)
                parts.Add(f.Key);
        }

        return string.Join(" ", parts);
    }

    public static Dictionary<string, string> BuildEnv(IEnumerable<FlagOption> flags)
    {
        var env = new Dictionary<string, string>(StringComparer.OrdinalIgnoreCase);
        foreach (var f in flags)
        {
            if (f.Kind != FlagKind.Env) continue;
            if (f.IsChecked)
            {
                if (!string.IsNullOrWhiteSpace(f.Value)) env[f.Key] = f.Value!;
            }
            else if (!string.IsNullOrWhiteSpace(f.OffValue))
            {
                // An environment switch that is on by default has to send its off value.
                env[f.Key] = f.OffValue!;
            }
        }
        return env;
    }
}
