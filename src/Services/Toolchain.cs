using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.IO.Compression;
using System.Linq;
using System.Net.Http;
using System.Security.Cryptography;
using System.Threading;
using System.Threading.Tasks;

namespace ViceLauncher.Services;

/// <summary>What a source build needs before it can work at all, and how to get it.</summary>
public static class Toolchain
{
    private static bool? _hasCargo;
    private static bool? _hasLinker;

    public const string BuildToolsWinget =
        "install --id Microsoft.VisualStudio.2022.BuildTools -e --accept-package-agreements --accept-source-agreements " +
        "--override \"--quiet --wait --norestart --add Microsoft.VisualStudio.Workload.VCTools --includeRecommended\"";

    public static bool HasCargo
    {
        get
        {
            if (_hasCargo is null)
            {
                if (!Runs("cargo", "--version"))
                {
                    // rustup writes its bin folder into the user PATH; a process started before
                    // that cannot see it, so add it by hand.
                    var cargo = Path.Combine(
                        Environment.GetFolderPath(Environment.SpecialFolder.UserProfile), ".cargo", "bin");
                    if (File.Exists(Path.Combine(cargo, "cargo.exe"))) PrependPath(cargo);
                }

                _hasCargo = Runs("cargo", "--version");
            }

            return _hasCargo.Value;
        }
    }

    public static bool HasMsvcLinker
    {
        get
        {
            if (_hasLinker is null) _hasLinker = FindLinker() is not null;
            return _hasLinker.Value;
        }
    }

    public static bool Ready => HasCargo && HasMsvcLinker;

    public static string? FindLinker()
    {
        // On PATH (a developer prompt, or a machine-wide setup).
        var path = Environment.GetEnvironmentVariable("PATH") ?? "";
        foreach (var dir in path.Split(';', StringSplitOptions.RemoveEmptyEntries))
        {
            try
            {
                var candidate = Path.Combine(dir.Trim(), "link.exe");
                if (File.Exists(candidate)) return candidate;
            }
            catch { }
        }

        // Any Visual Studio install that has the C++ toolset.
        try
        {
            var vswhere = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.ProgramFilesX86),
                "Microsoft Visual Studio", "Installer", "vswhere.exe");
            if (!File.Exists(vswhere)) return null;

            var psi = new ProcessStartInfo(vswhere,
                "-latest -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath")
            {
                UseShellExecute = false,
                RedirectStandardOutput = true,
                CreateNoWindow = true
            };
            using var p = Process.Start(psi);
            if (p is null) return null;
            var root = p.StandardOutput.ReadToEnd().Trim();
            p.WaitForExit(5000);
            if (root.Length == 0) return null;

            var tools = Path.Combine(root, "VC", "Tools", "MSVC");
            if (!Directory.Exists(tools)) return null;

            return Directory.EnumerateFiles(tools, "link.exe", SearchOption.AllDirectories).FirstOrDefault();
        }
        catch
        {
            return null;
        }
    }

    /// <summary>The message shown next to a port whose build cannot start on this PC.</summary>
    public static string? MissingReason(bool needsBuild)
    {
        if (!needsBuild) return null;
        if (!HasCargo) return "Rust is not installed. The build needs cargo from rustup.rs.";
        // cargo without the MSVC linker is handled: the build switches to Rust's GNU toolchain.
        return null;
    }

    /// <summary>True when builds will use Rust's GNU toolchain instead of MSVC.</summary>
    public static bool UsesGnu => HasCargo && !HasMsvcLinker;

    /// <summary>
    /// How many rustc jobs a build should run. One crate can take a gigabyte, and rustc dies with
    /// "out of memory" when a low-RAM PC starts one per core (Vice-Tay on 16 GB in #174).
    /// </summary>
    public static int CargoJobsFor(int ramGb, int cores) =>
        Math.Max(1, Math.Min(Math.Max(1, cores), Math.Max(1, ramGb / 8)));

    public static int CargoJobs() =>
        CargoJobsFor(SystemInfo.Detect().RamGb, Environment.ProcessorCount);

    /// <summary>
    /// No C++ workload? Use Rust's GNU toolchain instead: it needs no administrator rights, only the
    /// MinGW linker, which we install per user if it is missing.
    /// </summary>
    public static async Task<(Dictionary<string, string> Env, bool Ok)> PrepareGnuAsync(Action<string> log, CancellationToken ct)
    {
        var env = new Dictionary<string, string>();

        var gcc = FindMingwGcc();
        if (gcc is null)
        {
            log("No C++ build tools and no MinGW found. Installing a portable MinGW (per user)…");
            try
            {
                await Runner.RunAsync("winget", Path.GetTempPath(),
                    "install --id BrechtSanders.WinLibs.POSIX.UCRT -e --accept-package-agreements --accept-source-agreements",
                    null, log, ct);
            }
            catch (Exception ex)
            {
                log("winget failed: " + ex.Message);
            }
            gcc = FindMingwGcc();
        }
        if (gcc is null) return (env, false);

        var toolchains = RunCapture("rustup", "toolchain list");
        var listed = toolchains.Contains("x86_64-pc-windows-gnu", StringComparison.OrdinalIgnoreCase);
        var healthy = false;
        if (listed)
        {
            // A toolchain can be listed and still be half-installed (an interrupted download), which
            // makes every cargo call fail with "missing manifest". Ask it for its version.
            var probe = await Runner.RunAsync("rustup", Path.GetTempPath(),
                "run stable-x86_64-pc-windows-gnu rustc -vV", null, _ => { }, ct);
            healthy = probe == 0;
            if (!healthy)
                log("The Rust GNU toolchain is incomplete. Repairing it (one time)…");
        }
        if (!healthy)
        {
            log("Installing Rust's GNU toolchain (no administrator rights needed)…");
            try
            {
                await Runner.RunAsync("rustup", Path.GetTempPath(),
                    "toolchain install stable-x86_64-pc-windows-gnu --profile minimal"
                    + (listed ? " --force" : ""), null, log, ct);
            }
            catch (Exception ex)
            {
                log("rustup failed: " + ex.Message);
                return (env, false);
            }
            var check = await Runner.RunAsync("rustup", Path.GetTempPath(),
                "run stable-x86_64-pc-windows-gnu rustc -vV", null, _ => { }, ct);
            if (check != 0)
            {
                log("The Rust GNU toolchain still does not start; the build will use the MSVC toolchain.");
                return (env, false);
            }
        }

        var mingwBin = Path.GetDirectoryName(gcc)!;
        env["RUSTUP_TOOLCHAIN"] = "stable-x86_64-pc-windows-gnu";
        env["PATH"] = mingwBin + ";" + (Environment.GetEnvironmentVariable("PATH") ?? "");
        env["CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER"] = gcc;
        log("Building with Rust's GNU toolchain via " + Path.GetFileName(gcc) + ".");
        return (env, true);
    }

    public static string? FindMingwGcc()
    {
        var path = Environment.GetEnvironmentVariable("PATH") ?? "";
        foreach (var dir in path.Split(';', StringSplitOptions.RemoveEmptyEntries))
        {
            try
            {
                var candidate = Path.Combine(dir.Trim(), "x86_64-w64-mingw32-gcc.exe");
                if (File.Exists(candidate)) return candidate;
            }
            catch { }
        }

        var roots = new[]
        {
            Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "Microsoft", "WinGet", "Packages"),
            @"C:\msys64\mingw64\bin",
            @"C:\mingw64\bin"
        };

        foreach (var root in roots)
        {
            try
            {
                if (!Directory.Exists(root)) continue;
                foreach (var package in Directory.EnumerateDirectories(root))
                {
                    var direct = Path.Combine(package, "mingw64", "bin", "x86_64-w64-mingw32-gcc.exe");
                    if (File.Exists(direct)) return direct;
                }

                var inRoot = Path.Combine(root, "x86_64-w64-mingw32-gcc.exe");
                if (File.Exists(inRoot)) return inRoot;
            }
            catch { }
        }

        return null;
    }

    private static string RunCapture(string exe, string args)
    {
        try
        {
            var psi = new ProcessStartInfo(exe, args)
            {
                UseShellExecute = false,
                RedirectStandardOutput = true,
                RedirectStandardError = true,
                CreateNoWindow = true
            };
            using var p = Process.Start(psi);
            if (p is null) return "";
            var text = p.StandardOutput.ReadToEnd() + p.StandardError.ReadToEnd();
            p.WaitForExit(30000);
            return text;
        }
        catch
        {
            return "";
        }
    }

    /// <summary>git is needed before a source checkout exists; install it instead of asking.</summary>
    public static async Task EnsureGitAsync(Action<string> log, CancellationToken ct)
    {
        if (FindGit(log)) return;

        log("git is missing — installing it with winget…");
        await WingetAsync("--id Git.Git -e", log, ct);

        if (FindGit(log))
        {
            log("git is installed.");
            return;
        }

        throw new InvalidOperationException(
            "git is installed on this PC but Windows does not expose it to programs. " +
            "Install Git for Windows from git-scm.com, keep the option \"Git from the command line\", then press Retry install.");
    }

    /// <summary>
    /// git is often installed without being on this process's PATH — winget installs it after the
    /// app started, or the PATH entry is missing. Look in the usual places and use it directly.
    /// </summary>
    public static bool FindGit(Action<string>? log = null)
    {
        if (Runs("git", "--version")) return true;

        RefreshPath();
        if (Runs("git", "--version")) return true;

        var local = Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData);
        var roots = new[]
        {
            Environment.GetFolderPath(Environment.SpecialFolder.ProgramFiles),
            Environment.GetFolderPath(Environment.SpecialFolder.ProgramFilesX86),
            Path.Combine(local, "Programs"),
            Path.Combine(local, "Microsoft", "WinGet", "Links")
        };

        foreach (var root in roots)
        {
            if (string.IsNullOrWhiteSpace(root)) continue;

            foreach (var dir in new[] { Path.Combine(root, "Git", "cmd"), Path.Combine(root, "Git", "bin"), root })
            {
                var exe = Path.Combine(dir, "git.exe");
                if (!File.Exists(exe)) continue;

                PrependPath(dir);
                if (!Runs("git", "--version")) continue;

                log?.Invoke("git found at " + exe + ".");
                return true;
            }
        }

        return false;
    }

    /// <summary>Adds a folder to this process's PATH so a tool installed mid-session is found.</summary>
    private static void PrependPath(string dir)
    {
        try
        {
            if (string.IsNullOrWhiteSpace(dir)) return;

            var clean = dir.TrimEnd('\\');
            var current = Environment.GetEnvironmentVariable("PATH") ?? "";
            var known = current.Split(';', StringSplitOptions.RemoveEmptyEntries)
                               .Any(p => string.Equals(p.TrimEnd('\\'), clean, StringComparison.OrdinalIgnoreCase));
            if (known) return;

            Environment.SetEnvironmentVariable("PATH", clean + ";" + current);
        }
        catch
        {
            // a PATH we cannot edit is not fatal: the caller falls back to its error message
        }
    }

    /// <summary>Re-reads the machine and user PATH; installers update it, running processes do not.</summary>
    private static void RefreshPath()
    {
        try
        {
            const string machine = @"HKEY_LOCAL_MACHINE\SYSTEM\CurrentControlSet\Control\Session Manager\Environment";
            var values = new[]
            {
                Microsoft.Win32.Registry.GetValue(@"HKEY_CURRENT_USER\Environment", "Path", null) as string,
                Microsoft.Win32.Registry.GetValue(machine, "Path", null) as string
            };

            foreach (var raw in values)
            {
                if (string.IsNullOrWhiteSpace(raw)) continue;

                foreach (var entry in Environment.ExpandEnvironmentVariables(raw)
                                               .Split(';', StringSplitOptions.RemoveEmptyEntries))
                    PrependPath(entry);
            }
        }
        catch
        {
            // keep the PATH we have
        }
    }

    /// <summary>Rust is needed for source builds; install rustup instead of asking.</summary>
    public static async Task EnsureRustAsync(Action<string> log, CancellationToken ct)
    {
        if (Runs("cargo", "--version")) return;

        log("Rust is missing — installing rustup with winget…");
        await WingetAsync("--id Rustlang.Rustup -e", log, ct);
        Refresh();
        if (HasCargo)
        {
            log("Rust is installed.");
            await EnsureDefaultToolchainAsync(log, ct);
            return;
        }

        log("winget could not install Rust; downloading rustup directly…");
        await InstallRustupDirectAsync(log, ct);
        Refresh();
        if (HasCargo)
        {
            log("Rust is installed.");
            await EnsureDefaultToolchainAsync(log, ct);
            return;
        }

        throw new InvalidOperationException(
            "Rust could not be installed automatically. Install rustup from rustup.rs, then press Retry install.");
    }

    public static bool HasVcRuntime =>
        File.Exists(Path.Combine(Environment.SystemDirectory, "VCRUNTIME140.dll"));

    /// <summary>MSVC-built ports need the Microsoft C runtime; install it so a fresh PC can run them.</summary>
    public static async Task EnsureVcRuntimeAsync(Action<string> log, CancellationToken ct)
    {
        if (HasVcRuntime) return;

        log("The Visual C++ runtime is missing — installing it with winget…");
        await WingetAsync("--id Microsoft.VCRedist.2015+.x64 -e", log, ct);
        if (HasVcRuntime) log("Visual C++ runtime installed.");
    }

    private const string DxcUrl =
        "https://github.com/microsoft/DirectXShaderCompiler/releases/download/v1.10.2611/dxc_2026_11_26.zip";
    private const string DxcSha256 = "c3a3a2ae487b80907671eb2b141749a875fe316f50de228d1bf20eb96374f113";
    private static readonly string[] DxcFiles = { "dxc.exe", "dxcompiler.dll", "dxil.dll" };

    /// <summary>
    /// The DirectX Shader Compiler some source builds call: the one the user named in DXC, one from an
    /// installed Windows SDK, the copy we keep, or a fresh download. Null means the caller reports it.
    /// </summary>
    public static async Task<string?> EnsureDxcAsync(Action<string> log, CancellationToken ct)
    {
        var named = Environment.GetEnvironmentVariable("DXC");
        if (!string.IsNullOrWhiteSpace(named) && File.Exists(named)) return named;

        var kits = new[]
        {
            Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.ProgramFilesX86),
                "Windows Kits", "10", "bin"),
            Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.ProgramFiles),
                "Windows Kits", "10", "bin")
        };
        var sdk = kits.Where(Directory.Exists)
                      .SelectMany(kit => { try { return Directory.GetDirectories(kit); } catch { return Array.Empty<string>(); } })
                      // Version folders sort as their name reads (10.0.22621.0 above 10.0.19041.0).
                      .OrderByDescending(dir => Path.GetFileName(dir) ?? "", StringComparer.OrdinalIgnoreCase)
                      .Select(dir => Path.Combine(dir, "x64", "dxc.exe"))
                      .FirstOrDefault(File.Exists);
        if (sdk is not null) return sdk;

        var folder = Path.Combine(PathService.LocalRoot, "tools", "dxc");
        var local = Path.Combine(folder, "dxc.exe");
        if (DxcFiles.All(name => File.Exists(Path.Combine(folder, name)))) return local;

        log("Downloading the DirectX Shader Compiler (about 100 MB, once)…");
        var zip = Path.Combine(Path.GetTempPath(), "ViceLauncher-tools", "dxc.zip");
        try
        {
            Directory.CreateDirectory(Path.GetDirectoryName(zip)!);
            using (var http = new HttpClient { Timeout = TimeSpan.FromMinutes(5) })
            {
                var bytes = await http.GetByteArrayAsync(DxcUrl, ct);
                var actual = Convert.ToHexString(SHA256.HashData(bytes));
                if (!actual.Equals(DxcSha256, StringComparison.OrdinalIgnoreCase))
                {
                    log("The DirectX Shader Compiler download did not match its SHA-256, so it was not used.");
                    return null;
                }
                await File.WriteAllBytesAsync(zip, bytes, ct);
            }

            using (var archive = ZipFile.OpenRead(zip))
            {
                var entries = DxcFiles
                    .Select(name => (Name: name, Entry: archive.GetEntry("bin/x64/" + name)))
                    .ToList();
                if (entries.Any(e => e.Entry is null)) return null;

                Directory.CreateDirectory(folder);
                foreach (var (name, entry) in entries)
                    entry!.ExtractToFile(Path.Combine(folder, name), true);
            }

            log("DirectX Shader Compiler ready.");
            return local;
        }
        catch (Exception ex) when (ex is not OperationCanceledException)
        {
            log("Could not download the DirectX Shader Compiler: " + ex.Message);
            return null;
        }
        finally
        {
            try { if (File.Exists(zip)) File.Delete(zip); } catch { }
        }
    }

    private static async Task WingetAsync(string installArgs, Action<string> log, CancellationToken ct)
    {
        var args = $"install {installArgs} --accept-package-agreements --accept-source-agreements --disable-interactivity";
        var alreadyInstalled = false;

        // winget exits non-zero when the package is already installed and has no upgrade; asking
        // for elevation in that case only produces a pointless UAC prompt.
        Action<string> watch = line =>
        {
            if (line.Contains("already installed", StringComparison.OrdinalIgnoreCase) ||
                line.Contains("No newer package versions", StringComparison.OrdinalIgnoreCase) ||
                line.Contains("No applicable upgrade", StringComparison.OrdinalIgnoreCase))
                alreadyInstalled = true;

            log(line);
        };

        try
        {
            var code = await Runner.RunAsync("winget", Path.GetTempPath(), args, null, watch, ct);
            if (code == 0) return;
        }
        catch (Exception ex)
        {
            log("winget failed: " + ex.Message);
        }

        if (alreadyInstalled)
        {
            // The package is there; the caller looks for the tool itself.
            return;
        }

        // Some installers are per-machine: retry once with the Windows elevation prompt.
        try
        {
            var psi = new ProcessStartInfo("winget", args)
            {
                UseShellExecute = true,
                Verb = "runas"
            };
            using var p = Process.Start(psi);
            if (p is not null) await p.WaitForExitAsync(ct);
        }
        catch (Exception ex)
        {
            log("winget could not be elevated: " + ex.Message);
        }
    }

    private static async Task InstallRustupDirectAsync(Action<string> log, CancellationToken ct)
    {
        try
        {
            var dir = Path.Combine(Path.GetTempPath(), "ViceLauncher-tools");
            Directory.CreateDirectory(dir);
            var exe = Path.Combine(dir, "rustup-init.exe");

            using (var http = new HttpClient { Timeout = TimeSpan.FromMinutes(5) })
            {
                const string url = "https://static.rust-lang.org/rustup/dist/x86_64-pc-windows-msvc/rustup-init.exe";
                var bytes = await http.GetByteArrayAsync(url, ct);

                // rust.dev publishes a SHA-256 next to every installer; check it before running anything.
                var published = (await http.GetStringAsync(url + ".sha256", ct)).Trim();
                var expected = published.Split(new[] { ' ', '\t' }, StringSplitOptions.RemoveEmptyEntries)
                                        .FirstOrDefault() ?? "";
                var actual = Convert.ToHexString(SHA256.HashData(bytes));
                if (expected.Length != 64 || !actual.Equals(expected, StringComparison.OrdinalIgnoreCase))
                {
                    log("The rustup download did not match its published SHA-256, so it was not run. " +
                        "Install Rust with winget or from rustup.rs instead.");
                    return;
                }

                log("rustup-init.exe matches its published SHA-256.");
                await File.WriteAllBytesAsync(exe, bytes, ct);
            }

            var code = await Runner.RunAsync(exe, dir,
                "-y --default-toolchain stable --profile default --no-modify-path", null, log, ct);
            log("rustup-init exited with " + code + ".");
        }
        catch (Exception ex)
        {
            log("Direct rustup install failed: " + ex.Message);
        }
    }

    /// <summary>rustup on its own may have no toolchain selected; give it the stable one.</summary>
    private static async Task EnsureDefaultToolchainAsync(Action<string> log, CancellationToken ct)
    {
        try
        {
            var list = RunCapture("rustup", "toolchain list");
            if (list.Contains("stable", StringComparison.OrdinalIgnoreCase)) return;

            log("Installing Rust's stable toolchain (about 200 MB, once)…");
            await Runner.RunAsync("rustup", Path.GetTempPath(),
                "toolchain install stable --profile minimal", null, log, ct);
        }
        catch (Exception ex)
        {
            log("Could not install the stable toolchain: " + ex.Message);
        }
    }

    private static bool Runs(string exe, string args)
    {
        try
        {
            var psi = new ProcessStartInfo(exe, args)
            {
                UseShellExecute = false,
                RedirectStandardOutput = true,
                RedirectStandardError = true,
                CreateNoWindow = true
            };
            using var p = Process.Start(psi);
            if (p is null) return false;
            // A first run of a freshly installed toolchain can take 5-15 s behind an antivirus scan;
            // a process still starting is not a missing toolchain.
            if (!p.WaitForExit(30000)) return true;
            return p.ExitCode == 0;
        }
        catch
        {
            return false;
        }
    }

    public static void Refresh()
    {
        RefreshPath();
        _hasCargo = null;
        _hasLinker = null;
    }
}
