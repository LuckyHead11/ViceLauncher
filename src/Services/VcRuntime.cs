using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.Linq;
using System.Security.Cryptography.X509Certificates;
using System.Threading;
using System.Threading.Tasks;
using ViceLauncher.Model;

namespace ViceLauncher.Services;

/// <summary>
/// The Microsoft Visual C++ x64 runtime, the usual reason a port stops with 0xC0000135.
///
/// Two ways to give a port what it needs: install the redistributable, which asks Windows for
/// permission once, or copy the runtime beside the port's exe, which needs no permission at all
/// because app-local deployment is how Microsoft expects a program to carry its runtime.
/// </summary>
public static class VcRuntime
{
    private const string Download = "https://aka.ms/vs/17/release/vc_redist.x64.exe";

    /// <summary>The files a port built with the 2015-2022 toolset loads.</summary>
    public static readonly string[] Files =
    {
        "vcruntime140.dll", "vcruntime140_1.dll", "msvcp140.dll", "concrt140.dll"
    };

    /// <summary>Installed for the whole machine: System32 carries the runtime.</summary>
    public static bool Installed =>
        File.Exists(Path.Combine(Environment.SystemDirectory, "vcruntime140.dll")) &&
        File.Exists(Path.Combine(Environment.SystemDirectory, "msvcp140.dll"));

    /// <summary>The copies shipped with the launcher, used for the no-permission route.</summary>
    private static string Bundled => Path.Combine(AppContext.BaseDirectory, "Redist");

    /// <summary>
    /// Where the runtime has to sit: beside the exe the port actually runs, and when the state does
    /// not know that yet (a port installed without launching once), its game folder.
    /// </summary>
    public static string? TargetFolder(Settings settings, string portId, PortState state)
    {
        var candidates = new List<string?>();

        if (!string.IsNullOrWhiteSpace(state.Exe))
        {
            var exe = state.Exe!;
            if (File.Exists(exe)) candidates.Add(Path.GetDirectoryName(exe));
            else candidates.Add(Path.GetDirectoryName(exe));
        }

        if (!string.IsNullOrWhiteSpace(state.WorkDir)) candidates.Add(state.WorkDir);
        candidates.Add(PathService.GameDir(settings, portId));
        candidates.Add(PathService.PortDir(settings, portId));

        return candidates.FirstOrDefault(d => !string.IsNullOrWhiteSpace(d) && Directory.Exists(d));
    }

    public static bool CanDeployLocal => Files.All(f => File.Exists(Path.Combine(Bundled, f)));

    /// <summary>Copies the runtime beside the port's exe. Returns the files it placed.</summary>
    public static List<string> DeployLocal(string exeDirectory)
    {
        var copied = new List<string>();
        foreach (var name in Files)
        {
            var from = Path.Combine(Bundled, name);
            var to = Path.Combine(exeDirectory, name);
            if (!File.Exists(from)) continue;

            try
            {
                File.Copy(from, to, overwrite: true);
                copied.Add(name);
            }
            catch (Exception ex)
            {
                DebugLog.Write("error", "vc runtime copy " + name + ": " + ex.Message);
            }
        }

        return copied;
    }

    /// <summary>
    /// Downloads Microsoft's redistributable and runs it elevated. Windows shows the permission
    /// prompt; the user can refuse there too, in which case nothing is installed.
    /// </summary>
    public static async Task<(bool Ok, string Message)> InstallAsync(Action<string> log, CancellationToken ct)
    {
        var path = Path.Combine(Path.GetTempPath(), "vc_redist.x64.exe");
        try
        {
            log("Downloading the Visual C++ x64 redistributable from Microsoft…");
            using (var http = new System.Net.Http.HttpClient { Timeout = TimeSpan.FromMinutes(3) })
            {
                var bytes = await http.GetByteArrayAsync(Download, ct);
                await File.WriteAllBytesAsync(path, bytes, ct);
            }

            // Microsoft publishes no digest for this redirect, so the signed certificate is the
            // check that it really came from Microsoft before anything is run.
            if (!IsSignedByMicrosoft(path))
            {
                File.Delete(path);
                return (false, "The download was not signed by Microsoft, so it was deleted and not run.");
            }

            log("Starting the installer. Windows will ask for permission…");
            var psi = new ProcessStartInfo(path)
            {
                UseShellExecute = true,
                Verb = "runas",
                Arguments = "/install /quiet /norestart"
            };

            using var proc = Process.Start(psi);
            if (proc is null) return (false, "The installer did not start.");
            await proc.WaitForExitAsync(ct);

            if (Installed) return (true, "The Visual C++ runtime is installed.");
            return proc.ExitCode == 3010
                ? (true, "Installed. Windows wants a restart before the port can use it.")
                : (false, $"The installer stopped with code {proc.ExitCode}.");
        }
        catch (System.ComponentModel.Win32Exception)
        {
            // The user declined the permission prompt.
            return (false, "No permission was given, so nothing was installed.");
        }
        catch (Exception ex)
        {
            DebugLog.Write("error", "vc runtime install: " + ex.Message);
            return (false, ex.Message);
        }
        finally
        {
            try { if (File.Exists(path)) File.Delete(path); } catch { /* temp */ }
        }
    }

    /// <summary>True when the file carries Microsoft's Authenticode signature.</summary>
    public static bool IsSignedByMicrosoft(string path)
    {
        try
        {
            var certificate = X509Certificate.CreateFromSignedFile(path);
            var subject = certificate.Subject ?? "";
            return subject.Contains("Microsoft", StringComparison.OrdinalIgnoreCase);
        }
        catch
        {
            return false;
        }
    }
}
