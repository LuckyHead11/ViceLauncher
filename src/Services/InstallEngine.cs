using System;
using System.Collections.Generic;
using System.IO;
using System.IO.Compression;
using System.Linq;
using System.Net.Http;
using System.Text.Json;
using System.Text.RegularExpressions;
using System.Threading;
using System.Threading.Tasks;
using ViceLauncher.Model;

namespace ViceLauncher.Services;

public enum Phase
{
    NotInstalled,
    Fetching,
    Extracting,
    Linking,
    Building,
    Ready,
    Running,
    Failed,
    Cancelled
}

public sealed record InstallProgress(Phase Phase, double? Percent, string Detail);

public sealed class InstallEngine
{
    private readonly Settings _settings;
    private readonly Effort _effort;
    private readonly Recipe _recipe;

    /// <summary>The release just installed, for the "What's new in ..." popup after an update.</summary>
    public string ReleaseTag { get; private set; } = "";
    public string ReleaseNotes { get; private set; } = "";
    public string ReleaseUrl { get; private set; } = "";

    public InstallEngine(Settings settings, Effort effort, Recipe recipe)
    {
        _settings = settings;
        _effort = effort;
        _recipe = recipe;
    }

    public string PortDir => PathService.PortDir(_settings, _effort.Id);

    /// <summary>Resolves a recipe path ("app\x.exe") against a port's folder; null when the recipe leaves it empty.</summary>
    public static string? ResolvePath(Settings settings, string id, string relative)
    {
        if (string.IsNullOrWhiteSpace(relative)) return null;
        var port = PathService.PortDir(settings, id);
        var replaced = relative
            .Replace("{port}", port)
            .Replace("{app}", PathService.AppDir(settings, id));
        return Path.IsPathRooted(replaced) ? replaced : Path.Combine(port, replaced);
    }

    public async Task<PortState> InstallAsync(PortState state, IProgress<InstallProgress> progress,
                                              Action<string> log, CancellationToken ct)
    {
        var id = _effort.Id;
        if (_effort.RepoGone)
            throw new InvalidOperationException(
                "This port's repository has been taken down, so it cannot be installed. " +
                "An install already on disk still runs.");
        if (string.Equals(_effort.Platform, "linux", StringComparison.OrdinalIgnoreCase))
            throw new InvalidOperationException(
                "This build is native to Linux, so it cannot be installed or run from Windows. " +
                "Use ViceLauncher on Linux for it.");
        // A private build, or one hosted without a repository, has nothing to fetch. Refusing here
        // stops the install before thousands of game files are linked into a port folder that can
        // never be finished (#193).
        if (_recipe.Source.Type is "git" or "release" &&
            string.IsNullOrWhiteSpace(_recipe.Repo))
            throw new InvalidOperationException(
                "This build is private: its author publishes no repository or download, so the launcher " +
                "cannot install it. Open its page for a link the author offers.");
        var gameRoot = _settings.GameFolder;
        if (string.IsNullOrWhiteSpace(gameRoot) || !Directory.Exists(gameRoot))
            throw new InvalidOperationException("No GTA VI folder selected.");

        PathService.EnsurePortDirs(_settings, id);
        var gameDir = PathService.GameDir(_settings, id);

        // 1. the game tree, hardlinked into the workspace
        var empty = state.Snapshot.Count == 0
                    || !Directory.Exists(gameDir)
                    || !Directory.EnumerateFileSystemEntries(gameDir).Any();
        if (empty || !string.Equals(state.GameRoot, gameRoot, StringComparison.OrdinalIgnoreCase))
        {
            progress.Report(new InstallProgress(Phase.Linking, null, "Linking game files"));
            state.GameRoot = gameRoot;
            state.Snapshot.Clear();
            if (Directory.Exists(gameDir))
            {
                foreach (var entry in Directory.GetFileSystemEntries(gameDir))
                    DeleteEntry(entry);
            }
            Directory.CreateDirectory(gameDir);

            var counter = new CallbackProgress(n => progress.Report(
                new InstallProgress(Phase.Linking, null, $"Linking game files · {n}")));
            var result = Hardlinker.Link(gameRoot!, gameDir, _recipe.Writable, counter, ct);
            log($"Linked {result.Linked} files, copied {result.Copied} of {result.Total}.");
            if (result.Copied > 0)
                log($"Copied {result.Copied} file(s) instead of linking — that uses real disk space.");
            if (result.Skipped > 0)
                log($"Skipped {result.Skipped} protected file(s) Windows would not share.");
            state.Snapshot = Hardlinker.Snapshot(gameRoot!);
        }

        // 2. the port itself
        switch (_recipe.Source.Type)
        {
            case "url":
                state.RefKind = "url";
                state.InstalledRef = await InstallUrlAsync(progress, log, ct);
                break;

            case "release":
                state.RefKind = "release";
                state.InstalledRef = await InstallReleaseAsync(progress, log, ct);
                break;
            case "git":
                await InstallGitAsync(progress, log, ct);
                state.RefKind = "git";
                state.InstalledRef = Runner.RunCapture("git", PathService.AppDir(_settings, id), "rev-parse HEAD");
                break;
            case "manual":
                throw new InvalidOperationException("This port has no automatic install; open its repository.");
        }

        // 3. whatever the project needs before it runs
        await PrepAsync(progress, log, ct);

        // A port that rewrote one of the linked game files did so through the link: report it once, here.
        // The installer only links the game folder, and a port that has not run cannot write through a
        // link, so a change here came from outside it: the game open in another port, a backup tool, or
        // a script the user ran. It is reported rather than failing the install (#81, #82).
        var changed = VerifyGameFolder(state);
        if (changed.Count > 0)
        {
            var names = string.Join(", ", changed.Take(3));
            if (_recipe.Prep.Type == "setup-cmd")
                throw new InvalidOperationException(
                    $"The port's own setup changed {changed.Count} of your game files: {names}. " +
                    "Check them in your game folder before playing.");

            log($"WARNING: {changed.Count} game file(s) changed while installing ({names}). The launcher " +
                "only links the game files, so another program wrote them: the game running in another " +
                "port, a backup or antivirus tool, or a script you ran. Check them if that was not you.");
            state.Snapshot = Hardlinker.Snapshot(state.GameRoot!);
        }

        state.Exe = ResolveExe(_recipe.Run.Exe);
        state.WorkDir = ResolveExe(_recipe.Run.WorkingDir);
        state.InstalledAt = DateTime.UtcNow;
        state.LastError = null;
        state.Phase = nameof(Phase.Ready);
        progress.Report(new InstallProgress(Phase.Ready, 100, "Ready"));
        log("Install finished.");
        return state;
    }

    /// <summary>
    /// A file the launcher hosts itself. The recipe carries the address and its SHA-256, so the
    /// download is checked before anything from it is unpacked or run.
    /// </summary>
    private async Task<string?> InstallUrlAsync(IProgress<InstallProgress> progress, Action<string> log, CancellationToken ct)
    {
        var address = _recipe.Source.Url;
        if (string.IsNullOrWhiteSpace(address) || !Uri.TryCreate(address, UriKind.Absolute, out var uri))
            throw new InvalidOperationException("This port has no download address in its recipe.");

        var name = Path.GetFileName(uri.AbsolutePath);
        if (string.IsNullOrWhiteSpace(name)) name = _effort.Id + ".zip";

        var archive = PathService.ArchiveDir(_settings, _effort.Id);
        Directory.CreateDirectory(archive);
        var file = Path.Combine(archive, name);

        var digest = string.IsNullOrWhiteSpace(_recipe.Source.Sha256)
            ? null
            : "sha256:" + _recipe.Source.Sha256.Trim().ToLowerInvariant();

        if (File.Exists(file) && digest is not null && Checksums.Matches(file, digest))
        {
            log("Using the archived copy.");
        }
        else
        {
            await DownloadAsync(address, file, 0, progress, log, ct);
        }

        if (digest is not null && !Checksums.Matches(file, digest))
        {
            try { File.Delete(file); } catch { }
            throw new InvalidOperationException(
                "The download does not match the checksum its recipe carries. Nothing was installed.");
        }

        log(digest is null ? "Downloaded; the recipe carries no checksum." : "SHA-256 matches the recipe.");

        var dest = string.Equals(_recipe.Source.Dest, "game", StringComparison.OrdinalIgnoreCase)
            ? PathService.GameDir(_settings, _effort.Id)
            : PathService.AppDir(_settings, _effort.Id);
        Directory.CreateDirectory(dest);

        if (file.EndsWith(".zip", StringComparison.OrdinalIgnoreCase))
        {
            progress.Report(new InstallProgress(Phase.Extracting, null, "Extracting " + name));
            var kept = ModInstaller.StashPortFiles(_settings, _effort.Id);
            try { ExtractFlat(file, dest, log); }
            finally { ModInstaller.RestorePortFiles(_settings, _effort.Id, kept); }
        }
        else
        {
            var target = Path.Combine(dest, Path.GetFileName(name));
            if (File.Exists(target)) File.Delete(target);
            File.Copy(file, target, false);
        }

        return "board:" + name;
    }

    private async Task<string?> InstallReleaseAsync(IProgress<InstallProgress> progress, Action<string> log, CancellationToken ct)
    {
        // A version the user picked wins over the recipe's latest/stable rule; "Latest" is the
        // recipe again. The tag is matched exactly, so an older or pre-release build is installable.
        var pinned = _settings.PortVersions.TryGetValue(_effort.Id, out var chosen)
            ? (chosen ?? "").Trim()
            : "";
        var preferred = _settings.PortAssets.TryGetValue(_effort.Id, out var pickedAsset)
            ? (pickedAsset ?? "").Trim()
            : "";
        var asset = await ResolveReleaseAsync(_recipe.Repo, _recipe.Source.Asset,
                                              pinned.Length > 0 ? pinned : _recipe.Source.Tag, ct,
                                              preferred);
        ReleaseTag = asset.Tag;
        ReleaseNotes = asset.Notes;
        ReleaseUrl = asset.HtmlUrl;
        log($"Release asset: {asset.Name} ({Megabytes(asset.Size)})");

        var archive = PathService.ArchiveDir(_settings, _effort.Id);
        Directory.CreateDirectory(archive);
        var file = Path.Combine(archive, asset.Name);

        var wasCached = File.Exists(file) && new FileInfo(file).Length == asset.Size;
        if (!wasCached)
            await DownloadAsync(asset.Url, file, asset.Size, progress, log, ct);
        else
            log("Using the archived copy.");

        // Size and SHA-256 before anything from it is run.
        var downloaded = new FileInfo(file);
        if (asset.Size > 0 && downloaded.Length != asset.Size)
        {
            try { downloaded.Delete(); } catch { }
            throw new InvalidOperationException(
                $"The download is incomplete ({downloaded.Length} of {asset.Size} bytes). Nothing was installed.");
        }

        if (!Checksums.Matches(file, asset.Digest))
        {
            // A copy kept from an older release can be stale; fetch it once before accusing it.
            if (wasCached)
            {
                log("The archived copy does not match the published checksum; downloading it again.");
                try { downloaded.Delete(); } catch { }
                await DownloadAsync(asset.Url, file, asset.Size, progress, log, ct);
                downloaded = new FileInfo(file);
            }

            if (!Checksums.Matches(file, asset.Digest))
            {
                try { downloaded.Delete(); } catch { }
                throw new InvalidOperationException(
                    "The downloaded file does not match the checksum GitHub publishes for this release. " +
                    "Nothing was installed — try again, and do not run that file by hand.");
            }
        }

        log(asset.Digest is null
            ? "No published checksum for this asset; size only."
            : "SHA-256 matches the published digest.");

        var isZip = file.EndsWith(".zip", StringComparison.OrdinalIgnoreCase);
        var dest = string.Equals(_recipe.Source.Dest, "game", StringComparison.OrdinalIgnoreCase)
            ? PathService.GameDir(_settings, _effort.Id)
            : PathService.AppDir(_settings, _effort.Id);
        Directory.CreateDirectory(dest);

        if (isZip)
        {
            progress.Report(new InstallProgress(Phase.Extracting, null, "Extracting " + asset.Name));
            var kept = ModInstaller.StashPortFiles(_settings, _effort.Id);
            try { ExtractFlat(file, dest, log); }
            finally { ModInstaller.RestorePortFiles(_settings, _effort.Id, kept); }
        }
        else
        {
            progress.Report(new InstallProgress(Phase.Extracting, null, "Placing " + asset.Name));
            var target = Path.Combine(dest, Path.GetFileName(asset.Name));

            // Delete any existing entry first: if it is a hardlink into the game folder, copying
            // over it would write through to the player's game file.
            if (File.Exists(target)) File.Delete(target);
            else if (Directory.Exists(target)) FsUtil.DeleteTree(target);

            File.Copy(file, target, false);
        }

        return asset.Tag;
    }

    private async Task InstallGitAsync(IProgress<InstallProgress> progress, Action<string> log, CancellationToken ct)
    {
        progress.Report(new InstallProgress(Phase.Building, null, "Checking git"));
        await Toolchain.EnsureGitAsync(log, ct);

        var app = PathService.AppDir(_settings, _effort.Id);
        Directory.CreateDirectory(app);
        // A port with no repository (a generic fallback or a build with no source link) must not
        // turn into a clone of https://github.com/.git.
        var url = _recipe.CloneUrl;
        if (string.IsNullOrWhiteSpace(_recipe.Repo) || string.IsNullOrWhiteSpace(url)
            || url.Contains("github.com/.git", StringComparison.OrdinalIgnoreCase))
            throw new InvalidOperationException(
                "This port has no repository to clone. Open its page, or set a repository link in Tools.");
        // A clone that died halfway leaves a .git without HEAD; treating that as a checkout makes
        // every later attempt run "git pull" and fail instead of cloning.
        var hasGit = Directory.Exists(Path.Combine(app, ".git"))
                     && File.Exists(Path.Combine(app, ".git", "HEAD"));

        progress.Report(new InstallProgress(Phase.Fetching, null,
            hasGit ? "Updating source" : "Cloning " + _recipe.Repo));

        var args = hasGit
            ? $"pull --ff-only"
            : $"clone --depth 1 --branch {_recipe.Branch} {url} \"{app}\"";

        if (!hasGit)
            foreach (var entry in Directory.EnumerateFileSystemEntries(app).ToList()) DeleteEntry(entry);

        var gitEnv = new Dictionary<string, string> { ["GIT_TERMINAL_PROMPT"] = "0" };
        // The checkout belongs to the launcher and a project's own setup can leave edits in
        // tracked files (issue #265); restore them so the update merges cleanly.
        if (hasGit)
            await Runner.RunAsync("git", app, "reset --hard -q HEAD", gitEnv, log, ct);

        var code = await Runner.RunAsync("git", app, args, gitEnv, log, ct);

        if (code != 0)
        {
            // A half-finished clone leaves a .git that makes every later "pull" fail: start clean next time.
            try
            {
                foreach (var entry in Directory.GetFileSystemEntries(app)) DeleteEntry(entry);
            }
            catch (Exception clearError)
            {
                log("Could not clear the checkout: " + clearError.Message);
            }
            throw new InvalidOperationException($"git exited with {code}. The checkout was cleared; Retry starts clean.");
        }
    }

    private async Task PrepAsync(IProgress<InstallProgress> progress, Action<string> log, CancellationToken ct)
    {
        var app = PathService.AppDir(_settings, _effort.Id);
        var gameDir = PathService.GameDir(_settings, _effort.Id);
        var gameExe = FindGameExe(gameDir);

        // A project whose setup reads a small config (VIctory-xmem's run.conf) gets it first.
        foreach (var file in _recipe.Files)
        {
            if (string.IsNullOrWhiteSpace(file.Path)) continue;
            var target = Path.Combine(app, file.Path.Replace('/', Path.DirectorySeparatorChar));
            Directory.CreateDirectory(Path.GetDirectoryName(target)!);
            File.WriteAllText(target, (file.Text ?? "")
                .Replace("{game}", gameDir)
                .Replace("{gameExe}", gameExe ?? "")
                .Replace("{port}", PathService.PortDir(_settings, _effort.Id)));
        }

        await FetchPrepFilesAsync(app, progress, log, ct);

        if (_recipe.Prep.Type is "cargo" or "setup-cmd")
        {
            Toolchain.Refresh();
            if (!Toolchain.HasCargo)
            {
                progress.Report(new InstallProgress(Phase.Building, null, "Installing Rust"));
                await Toolchain.EnsureRustAsync(log, ct);
                Toolchain.Refresh();
            }

            var missing = Toolchain.MissingReason(true);
            if (missing is not null)
                throw new InvalidOperationException(missing + " Install it, then press Retry install.");
        }

        var buildEnv = new Dictionary<string, string>();
        if (_recipe.Prep.Type is "cargo" or "setup-cmd" && Toolchain.UsesGnu)
        {
            var (env, ok) = await Toolchain.PrepareGnuAsync(log, ct);
            if (!ok)
                throw new InvalidOperationException(
                    "No C++ linker was found and MinGW could not be installed. Install Visual Studio's C++ workload, then press Retry install.");
            buildEnv = env;

            // A setup script that pins the MSVC target cannot use the GNU toolchain: patch our copy.
            if (_recipe.Prep.Type == "setup-cmd")
            {
                foreach (var script in Directory.EnumerateFiles(app, "*.ps1", SearchOption.TopDirectoryOnly)
                             .Concat(Directory.EnumerateFiles(app, "*.cmd", SearchOption.TopDirectoryOnly)))
                {
                    try
                    {
                        var text = File.ReadAllText(script);
                        if (!text.Contains("x86_64-pc-windows-msvc", StringComparison.Ordinal)) continue;
                        File.WriteAllText(script, text.Replace("x86_64-pc-windows-msvc", "x86_64-pc-windows-gnu"));
                        log("Auto-fix: " + Path.GetFileName(script) + " pinned the MSVC target; switched to the GNU target for this PC.");
                    }
                    catch (Exception ex)
                    {
                        log("Could not patch " + Path.GetFileName(script) + ": " + ex.Message);
                    }
                }
            }
        }

        if (_recipe.Prep.Type is "cargo" or "setup-cmd" && !Toolchain.UsesGnu)
        {
            progress.Report(new InstallProgress(Phase.Building, null, "Checking the Visual C++ runtime"));
            await Toolchain.EnsureVcRuntimeAsync(log, ct);
        }

        switch (_recipe.Prep.Type)
        {            case "cargo":
            {
                // A recipe that names its own profile cannot also be given --release: cargo refuses both.
                var extra = _recipe.Prep.Args.Trim();
                if (!extra.Contains("--jobs", StringComparison.Ordinal)
                    && !extra.Contains(" -j", StringComparison.Ordinal))
                    extra = (extra + " --jobs " + Toolchain.CargoJobs()).Trim();
                var profile = extra.Contains("--profile", StringComparison.Ordinal) ? "" : "--release ";
                var cargoArgs = "build " + profile + extra;
                if (cargoArgs.Trim() == "build") cargoArgs = "build --release";
                progress.Report(new InstallProgress(Phase.Building, null, "Checking Rust"));
                await Runner.CheckAsync("cargo", "--version", ct);
                if (_recipe.Prep.Dxc)
                {
                    progress.Report(new InstallProgress(Phase.Building, null, "Checking the DirectX Shader Compiler"));
                    var dxc = await Toolchain.EnsureDxcAsync(log, ct);
                    if (dxc is null)
                        throw new InvalidOperationException(
                            "This port's build needs the DirectX Shader Compiler (dxc.exe), and it could not be found or downloaded. " +
                            "Install the Windows SDK, or set DXC to a dxc.exe path.");
                    buildEnv["DXC"] = dxc;
                }
                progress.Report(new InstallProgress(Phase.Building, null, "Building with cargo"));
                log("cargo " + cargoArgs);
                var code = await Runner.RunAsync("cargo", app, cargoArgs, buildEnv.Count > 0 ? buildEnv : null, line =>
                {
                    log(line);
                    var shortLine = line.Length > 90 ? line[..90] : line;
                    progress.Report(new InstallProgress(Phase.Building, null, shortLine));
                }, ct);
                if (code != 0) throw new InvalidOperationException($"cargo exited with {code}. See the log.");
                break;
            }
            case "setup-cmd":
            {
                var setup = Path.Combine(app, "Setup.cmd");
                if (!File.Exists(setup)) throw new FileNotFoundException("Setup.cmd missing from the source.", setup);
                var args = _recipe.Prep.Args
                    .Replace("{game}", gameDir)
                    .Replace("{gameExe}", gameExe ?? "")
                    .Replace("{port}", PortDir);

                progress.Report(new InstallProgress(Phase.Building, null, "Running Setup.cmd"));
                log("Setup.cmd " + args);
                // These scripts end with `pause` on failure: close stdin so a failed setup cannot hang the install.
                var code = await Runner.RunAsync("cmd.exe", app, $"/c \"Setup.cmd {args} < NUL\"", buildEnv.Count > 0 ? buildEnv : null, _ => { }, ct);
                if (code != 0) throw new InvalidOperationException($"Setup.cmd exited with {code}. See the log.");
                break;
            }
            case "none":
            default:
                break;
        }
    }

    /// <summary>
    /// Downloads the files a port needs at build time but does not ship: some projects keep a
    /// separately licensed table out of the repository and ask a script to fetch it. The checksum
    /// is the point, so a mismatch deletes the file and stops the install.
    /// </summary>
    private async Task FetchPrepFilesAsync(string app, IProgress<InstallProgress> progress, Action<string> log,
                                           CancellationToken ct)
    {
        foreach (var file in _recipe.Prep.Files)
        {
            if (string.IsNullOrWhiteSpace(file.Path) || string.IsNullOrWhiteSpace(file.Url)) continue;
            // A file the port's docs call Windows-only is skipped elsewhere (VODKA's Agility runtime).
            if (file.WindowsOnly && !OperatingSystem.IsWindows()) continue;

            var target = Path.Combine(app, file.Path.Replace('/', '\\'));
            var digest = string.IsNullOrWhiteSpace(file.Sha256) ? "" : "sha256:" + file.Sha256.Trim();
            var name = Path.GetFileName(target);

            if (digest.Length > 0 && Checksums.Matches(target, digest))
            {
                log(name + " is already there and matches its checksum.");
                continue;
            }

            progress.Report(new InstallProgress(Phase.Fetching, null, "Fetching " + name));
            log("Fetching " + name + ", which this port supplies separately from its source.");
            Directory.CreateDirectory(Path.GetDirectoryName(target)!);
            await DownloadAsync(file.Url, target, 0, progress, log, ct);

            if (digest.Length > 0 && !Checksums.Matches(target, digest))
            {
                try { File.Delete(target); } catch { }
                throw new InvalidOperationException(
                    name + " did not match the checksum this port publishes for it. The file was deleted.");
            }
            log("SHA-256 matches the published digest.");
        }
    }

    private async Task DownloadAsync(string url, string file, long expected, IProgress<InstallProgress> progress,
                                     Action<string> log, CancellationToken ct)
    {
        // A Gitea mirror's asset redirect (lucia.st) can time out or be filtered while the original
        // GitHub release still answers. Try that source before giving up on the attempt (#291).
        var candidates = new List<string> { url };
        candidates.AddRange(MirrorFallbacks(url));
        Exception? last = null;
        for (var attempt = 1; attempt <= 3; attempt++)
        {
            for (var i = 0; i < candidates.Count; i++)
            {
                var candidate = candidates[i];
                try
                {
                    await DownloadOnceAsync(candidate, file, expected, progress, ct);
                    if (i > 0) log("Downloaded from GitHub after the mirror download failed.");
                    else if (attempt > 1) log("Download completed after retrying.");
                    return;
                }
                catch (Exception ex) when (!ct.IsCancellationRequested
                                           && (IsTransientNetwork(ex) || IsHttpStatusFailure(ex)))
                {
                    last = ex;
                    try { if (File.Exists(file)) File.Delete(file); } catch { }
                    if (i + 1 < candidates.Count && !ct.IsCancellationRequested)
                    {
                        log($"Mirror download failed ({NetworkReason(ex)}); trying GitHub instead.");
                        continue;
                    }
                    if (attempt < 3 && !ct.IsCancellationRequested)
                    {
                        log($"Download interrupted ({NetworkReason(ex)}); retrying {attempt + 1} of 3.");
                        await Task.Delay(TimeSpan.FromSeconds(2 * attempt), ct);
                    }
                }
            }
        }
        var reason = NetworkReason(last!);
        log("Download failed after 3 attempts: " + reason);
        throw new InvalidOperationException("The download connection failed after 3 attempts: " + reason, last);
    }

    /// <summary>Original GitHub download URLs for a Gitea/lucia.st mirror asset, when it has a GitHub form.</summary>
    internal static List<string> MirrorFallbacks(string url)
    {
        var out_ = new List<string>();
        if (!Uri.TryCreate(url, UriKind.Absolute, out var uri)) return out_;
        var host = uri.Host.ToLowerInvariant();
        var seg = uri.AbsolutePath.Split('/', StringSplitOptions.RemoveEmptyEntries);
        void AddGitHub(string owner, string repo, string tag, string asset)
        {
            if (owner.Length == 0 || repo.Length == 0 || tag.Length == 0 || asset.Length == 0) return;
            var fallback = $"https://github.com/{owner}/{repo}/releases/download/{tag}/{asset}";
            if (!string.Equals(fallback, url, StringComparison.OrdinalIgnoreCase)) out_.Add(fallback);
        }
        if (host == "git.gtahub.st")
        {
            if (seg.Length >= 6 && seg[0].Equals("github", StringComparison.OrdinalIgnoreCase)
                && seg[1].Contains("--") && seg[2].Equals("releases", StringComparison.OrdinalIgnoreCase)
                && seg[3].Equals("download", StringComparison.OrdinalIgnoreCase))
            {
                var parts = seg[1].Split("--", 2);
                AddGitHub(parts[0], parts[1], seg[4], string.Join("/", seg.Skip(5)));
            }
            else if (seg.Length >= 5 && seg[2].Equals("releases", StringComparison.OrdinalIgnoreCase)
                     && seg[3].Equals("download", StringComparison.OrdinalIgnoreCase))
            {
                AddGitHub(seg[0], seg[1], seg[4], string.Join("/", seg.Skip(5)));
            }
        }
        else if (host == "lucia.st")
        {
            if (seg.Length >= 4 && seg[0].Equals("releases", StringComparison.OrdinalIgnoreCase)
                && seg[1].Contains("--"))
            {
                var parts = seg[1].Split("--", 2);
                AddGitHub(parts[0], parts[1], seg[2], string.Join("/", seg.Skip(3)));
            }
        }
        else if (host == "git.larpcity.xyz" && seg.Length >= 5
                 && seg[2].Equals("releases", StringComparison.OrdinalIgnoreCase)
                 && seg[3].Equals("download", StringComparison.OrdinalIgnoreCase))
        {
            AddGitHub(seg[0], seg[1], seg[4], string.Join("/", seg.Skip(5)));
        }
        return out_;
    }

    private static bool IsTransientNetwork(Exception ex) =>
        ex is HttpRequestException or IOException or TaskCanceledException;

    private static bool IsHttpStatusFailure(Exception ex) =>
        ex is InvalidOperationException && ex.Message.StartsWith("The download failed: HTTP", StringComparison.Ordinal);

    private static string NetworkReason(Exception ex)
    {
        var parts = new List<string>();
        for (var current = ex; current is not null; current = current.InnerException)
            if (!string.IsNullOrWhiteSpace(current.Message) && !parts.Contains(current.Message))
                parts.Add(current.Message);
        return string.Join(" ", parts);
    }

    private async Task DownloadOnceAsync(string url, string file, long expected, IProgress<InstallProgress> progress, CancellationToken ct)
    {
        using var http = new HttpClient { Timeout = TimeSpan.FromMinutes(20) };
        http.DefaultRequestHeaders.UserAgent.ParseAdd("ViceLauncher/1.5");
        using var res = await http.GetAsync(url, HttpCompletionOption.ResponseHeadersRead, ct);
        if (!res.IsSuccessStatusCode)
            throw new InvalidOperationException($"The download failed: HTTP {(int)res.StatusCode} {res.ReasonPhrase}.");

        var total = res.Content.Headers.ContentLength ?? expected;
        progress.Report(new InstallProgress(Phase.Fetching, 0, "Downloading " + Path.GetFileName(file)));

        await using var src = await res.Content.ReadAsStreamAsync(ct);
        await using var dst = File.Create(file);
        var buffer = new byte[81920];
        long read = 0;
        double lastPct = -5;
        var clock = System.Diagnostics.Stopwatch.StartNew();

        while (true)
        {
            var n = await src.ReadAsync(buffer, ct);
            if (n == 0) break;
            await dst.WriteAsync(buffer.AsMemory(0, n), ct);
            read += n;

            var pct = total > 0 ? read * 100.0 / total : 0;
            if (pct - lastPct >= 1)
            {
                lastPct = pct;
                progress.Report(new InstallProgress(Phase.Fetching, pct,
                    $"Downloading — {Megabytes(read)} of {Megabytes(total)}{TransferEta.Suffix(read, total, clock.Elapsed)}"));
            }
        }
    }

    private static void ExtractFlat(string zip, string dest, Action<string> log)
    {
        var temp = dest.TrimEnd('\\') + ".extract";
        try
        {
            if (Directory.Exists(temp)) FsUtil.DeleteTree(temp);
            ZipFile.ExtractToDirectory(zip, temp, true);

            // A zip that wraps everything in one folder gets flattened, so exe paths in recipes stay true.
            var entries = Directory.GetFileSystemEntries(temp);
            var source = entries.Length == 1 && Directory.Exists(entries[0]) ? entries[0] : temp;
            if (!string.Equals(source, temp, StringComparison.OrdinalIgnoreCase))
                log("Flattening " + Path.GetFileName(source) + " into the port folder.");

            foreach (var entry in Directory.GetFileSystemEntries(source))
            {
                var target = Path.Combine(dest, Path.GetFileName(entry));
                if (Directory.Exists(target)) FsUtil.DeleteTree(target);
                else if (File.Exists(target)) FsUtil.DeleteTree(target);

                if (Directory.Exists(entry)) Directory.Move(entry, target);
                else File.Move(entry, target);
            }
        }
        finally
        {
            if (Directory.Exists(temp)) FsUtil.DeleteTree(temp);
        }
    }

    private static void DeleteEntry(string path) => FsUtil.DeleteTree(path);

    public string? ResolveExe(string relative)
    {
        if (string.IsNullOrWhiteSpace(relative)) return null;
        var replaced = relative.Replace("{port}", PortDir).Replace("{app}", PathService.AppDir(_settings, _effort.Id));
        return Path.IsPathRooted(replaced) ? replaced : Path.Combine(PortDir, replaced);
    }

    internal const long ExpectedGameExeBytes = 120181760;
    internal const long MinGameExeBytes = 50L << 20;

    /// <summary>True for PE32+, false for PE32 (e.g. a 32-bit repack installer named like the game), null if unknown.</summary>
    internal static bool? Is64BitExe(string path)
    {
        try
        {
            using var fs = new FileStream(path, FileMode.Open, FileAccess.Read, FileShare.ReadWrite | FileShare.Delete);
            var head = new byte[0x40];
            if (fs.Read(head, 0, head.Length) < head.Length || head[0] != (byte)'M' || head[1] != (byte)'Z') return null;
            var offset = BitConverter.ToUInt32(head, 0x3C);
            if (offset == 0 || offset > 1 << 30) return null;
            fs.Position = offset;
            var pe = new byte[26];
            if (fs.Read(pe, 0, pe.Length) < pe.Length || pe[0] != (byte)'P' || pe[1] != (byte)'E'
                || pe[2] != 0 || pe[3] != 0) return null;
            var magic = BitConverter.ToUInt16(pe, 24);
            return magic == 0x20B ? true : magic == 0x10B ? false : null;
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException)
        {
            return null;
        }
    }

    internal static bool Is32BitProgram(string path) => Is64BitExe(path) == false;

    private static string BestGameCandidate(IEnumerable<string> candidates)
    {
        string? best = null;
        (int rank, bool expected, long size) bestRank = (-1, false, -1);
        foreach (var file in candidates)
        {
            var bits = Is64BitExe(file);
            long size;
            try { size = new FileInfo(file).Length; } catch { continue; }
            var rank = (bits == true ? 2 : bits is null ? 1 : 0, size == ExpectedGameExeBytes, size);
            if (best is null || rank.CompareTo(bestRank) > 0)
            {
                best = file;
                bestRank = rank;
            }
        }
        return best ?? "";
    }

    public static string? FindGameExe(string gameDir)
    {
        if (!Directory.Exists(gameDir)) return null;

        var files = Hardlinker.AllFiles(gameDir);
        var known = new[] { "game_scarlett_master.exe", "GTA6.exe", "Default.exe" };
        string? fallback = null;
        foreach (var name in known)
        {
            var same = files.Where(f =>
                string.Equals(Path.GetFileName(f), name, StringComparison.OrdinalIgnoreCase)).ToList();
            if (same.Count == 0) continue;
            var pick = BestGameCandidate(same);
            if (pick.Length == 0) continue;
            if (Is64BitExe(pick) == true) return pick;
            fallback ??= pick;
        }

        var others = files.Where(f => f.EndsWith(".exe", StringComparison.OrdinalIgnoreCase)).ToList();
        if (others.Count > 0)
        {
            var pick = BestGameCandidate(others);
            if (pick.Length > 0 && Is64BitExe(pick) == true) return pick;
            if (pick.Length > 0) fallback ??= pick;
        }
        return fallback;
    }

    /// <summary>
    /// When the chosen folder holds a 32-bit repack installer/shortcut named like the game, find the
    /// real 64-bit game executable there (3 levels) or in the parent folder (2 levels).
    /// </summary>
    public static string? FindRealGameExe(string? gameFolder, long minBytes = MinGameExeBytes)
    {
        if (string.IsNullOrWhiteSpace(gameFolder) || !Directory.Exists(gameFolder)) return null;
        var root = Path.GetFullPath(gameFolder).TrimEnd(Path.DirectorySeparatorChar, Path.AltDirectorySeparatorChar);
        var roots = new List<(string Dir, int Depth)> { (root, 3) };
        var parent = Directory.GetParent(root)?.FullName;
        if (!string.IsNullOrWhiteSpace(parent) && !string.Equals(parent, root, StringComparison.OrdinalIgnoreCase))
            roots.Add((parent, 2));
        var seen = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
        string? best = null;
        long bestSize = -1;
        foreach (var (start, maxDepth) in roots)
        {
            var queue = new Queue<(string Dir, int Depth)>();
            queue.Enqueue((start, 0));
            while (queue.Count > 0)
            {
                var (dir, depth) = queue.Dequeue();
                if (!seen.Add(dir)) continue;
                string[] entries;
                try { entries = Directory.GetFileSystemEntries(dir); } catch { continue; }
                foreach (var entry in entries)
                {
                    try
                    {
                        if (Directory.Exists(entry))
                        {
                            if (depth >= maxDepth) continue;
                            var info = new DirectoryInfo(entry);
                            if ((info.Attributes & FileAttributes.ReparsePoint) != 0) continue;
                            queue.Enqueue((entry, depth + 1));
                            continue;
                        }
                        if (!string.Equals(Path.GetFileName(entry), "game_scarlett_master.exe", StringComparison.OrdinalIgnoreCase))
                            continue;
                        var size = new FileInfo(entry).Length;
                        if (size < minBytes || Is64BitExe(entry) != true) continue;
                        if (size == ExpectedGameExeBytes) return entry;
                        if (size > bestSize) { best = entry; bestSize = size; }
                    }
                    catch (Exception ex) when (ex is IOException or UnauthorizedAccessException) { }
                }
            }
            if (best is not null) return best;
        }
        return best;
    }

    /// <summary>
    /// The game executable for a launch: the linked copy in the port workspace, or the folder
    /// chosen in Settings when the workspace has none (#328).
    /// </summary>
    public static string? FindLaunchGameExe(Settings settings, string id)
    {
        var found = FindGameExe(PathService.GameDir(settings, id));
        if (found is not null) return found;
        var folder = settings.GameFolder?.Trim();
        if (string.IsNullOrWhiteSpace(folder) || !Directory.Exists(folder)) return null;
        return FindRealGameExe(folder) ?? FindGameExe(folder);
    }

    /// <summary>A file whose change could be the port writing through a hardlink: the game's data or code.</summary>
    internal static bool IsGameAsset(string relative)
    {
        var name = relative.Replace('/', '\\');
        return name.EndsWith(".rpf", StringComparison.OrdinalIgnoreCase) ||
               name.EndsWith(".exe", StringComparison.OrdinalIgnoreCase);
    }
    public static List<string> VerifyGameFolder(PortState state)
    {
        if (string.IsNullOrWhiteSpace(state.GameRoot) || state.Snapshot.Count == 0) return new List<string>();
        return Hardlinker.Verify(state.GameRoot!, state.Snapshot);
    }

    private sealed record ReleaseAsset(string Name, string Url, long Size, string Tag, string? Digest,
                                       string Notes = "", string HtmlUrl = "");

    private static async Task<ReleaseAsset> ResolveReleaseAsync(string repo, string glob, string tagGlob,
                                                                CancellationToken ct, string preferred = "")
    {
        if (PortReleases.IsGitea(repo))
            return await ResolveGiteaReleaseAsync(repo, glob, tagGlob, ct);

        using var http = new HttpClient { Timeout = TimeSpan.FromSeconds(25) };
        http.DefaultRequestHeaders.UserAgent.ParseAdd("ViceLauncher/1.5");
        http.DefaultRequestHeaders.Accept.ParseAdd("application/vnd.github+json");

        // A build that ships on its own channel (an AMD or Linux package) lives on a prerelease
        // tag, which /releases/latest never returns: walk the release list and take the newest
        // tag that matches.
        var wanted = (tagGlob ?? "").Trim();
        var url = wanted.Length == 0
            ? $"https://api.github.com/repos/{repo}/releases/latest"
            : $"https://api.github.com/repos/{repo}/releases?per_page=50";
        using var response = await http.GetAsync(url, ct);
        if (response.StatusCode == System.Net.HttpStatusCode.NotFound)
            throw new InvalidOperationException("This project or its latest release is gone — repositories like these get taken down. Nothing was installed.");
        response.EnsureSuccessStatusCode();

        var json = await response.Content.ReadAsStringAsync(ct);
        using var doc = JsonDocument.Parse(json);
        JsonElement release;
        if (wanted.Length == 0)
        {
            release = doc.RootElement;
        }
        else
        {
            if (doc.RootElement.ValueKind != JsonValueKind.Array)
                throw new InvalidOperationException("GitHub did not return a release list for " + repo + ".");
            var tags = new List<string>();
            var found = false;
            JsonElement zipFallback = default;
            var hasZipFallback = false;
            release = default;
            foreach (var item in doc.RootElement.EnumerateArray())
            {
                if (item.TryGetProperty("draft", out var draft) && draft.ValueKind == JsonValueKind.True) continue;
                var name = item.TryGetProperty("tag_name", out var tagName) ? tagName.GetString() ?? "" : "";
                if (name.Length == 0) continue;
                tags.Add(name);
                if (found || !Hardlinker.GlobMatch(name, wanted)) continue;
                // The release must carry the file this recipe installs: the newest Larpcity build
                // is an UPDATE-only release with no FULL package, so the channel has to fall
                // through to the newest release that does have one.
                if (!item.TryGetProperty("assets", out var itemAssets)
                    || itemAssets.ValueKind != JsonValueKind.Array) continue;
                var usable = itemAssets.EnumerateArray()
                    .Where(a => a.TryGetProperty("name", out var an) && an.GetString() is { Length: > 0 }
                                && a.TryGetProperty("browser_download_url", out var au)
                                && (au.GetString() ?? "").Length > 0)
                    .ToList();
                var carries = usable.Any(a => Hardlinker.GlobMatch(a.GetProperty("name").GetString()!, glob));
                if (!carries)
                {
                    var zips = usable.Count(a => IsZip(a.GetProperty("name").GetString()!));
                    if (zips == 1 && !hasZipFallback)
                    {
                        zipFallback = item;
                        hasZipFallback = true;
                    }
                    continue;
                }
                release = item;
                found = true;
            }
            if (!found && hasZipFallback)
            {
                release = zipFallback;
                found = true;
            }
            if (!found)
                throw new InvalidOperationException(tags.Count == 0
                    ? $"GitHub returned no releases for {repo}. Try again in a moment."
                    : $"No release of {repo} matches \"{wanted}\". The newest are: "
                      + string.Join(", ", tags.Take(8)) + ".");
        }

        if (!release.TryGetProperty("assets", out var assets) || assets.ValueKind != JsonValueKind.Array)
            throw new InvalidOperationException("This release has no downloadable files.");

        var tag = release.TryGetProperty("tag_name", out var tn) ? tn.GetString() ?? "" : "";
        var notes = release.TryGetProperty("body", out var rb) ? rb.GetString() ?? "" : "";
        var pageUrl = release.TryGetProperty("html_url", out var rh) ? rh.GetString() ?? "" : "";

        var candidates = assets.EnumerateArray()
            .Select(a => new ReleaseAsset(
                a.TryGetProperty("name", out var n) ? n.GetString() ?? "" : "",
                a.TryGetProperty("browser_download_url", out var u) ? u.GetString() ?? "" : "",
                a.TryGetProperty("size", out var s) ? s.GetInt64() : 0,
                tag,
                a.TryGetProperty("digest", out var d) ? d.GetString() : null,
                notes, pageUrl))
            .Where(a => a.Name.Length > 0 && a.Url.Length > 0)
            .ToList();

        if (candidates.Count == 0) throw new InvalidOperationException("This release has no downloadable files.");

        var same = candidates.Where(a => Hardlinker.GlobMatch(a.Name, glob)).ToList();
        // A drop-in update patch beside the full package is never the build to install from scratch.
        var full = same.Where(a => !a.Name.Contains("dropin", StringComparison.OrdinalIgnoreCase)).ToList();
        if (full.Count > 0) same = full;
        ReleaseAsset? match = same.Count > 0 ? same[0] : null;
        if (match is null)
        {
            // A build that renames its zip (larp-dilih's Larp-dilih-*.zip became dilih-stable-*.zip)
            // leaves the pattern matching nothing. One zip in the release is that build: install it
            // rather than refusing, so updates keep working (#211). Several zips stay ambiguous and
            // still refuse, since picking one could install a different build (CNF's Linux package).
            var zips = candidates.Where(a => IsZip(a.Name)).ToList();
            if (zips.Count == 1) match = zips[0];
        }
        if (match is null)
            throw new InvalidOperationException($"Release {tag} of {repo} has no asset matching \"{glob}\". It has: "
                                                + string.Join(", ", candidates.Select(a => a.Name)) + ".");
        // A release can carry several builds (AMD/NVIDIA, Windows/Linux). Keep the one the user
        // picked: first the asset with the same variant kind (vendor + OS), then the one whose name
        // shares the most words, so a newer release with a changed version number still matches.
        if (preferred.Length > 0 && same.Count > 1)
        {
            var kind = AssetKind(preferred);
            match = same.OrderByDescending(a => AssetKind(a.Name) == kind ? 1 : 0)
                        .ThenByDescending(a => AssetAffinity(a.Name, preferred))
                        .ThenBy(a => a.Name, StringComparer.OrdinalIgnoreCase)
                        .First();
        }
        return match;
    }

    /// <summary>The vendor and OS an asset name names, e.g. "amd|windows" or "|windows" for the
    /// generic Windows build. Picking a build keeps this kind from release to release.</summary>
    internal static string AssetKind(string asset)
    {
        var name = asset.ToLowerInvariant();
        var vendor = name.Contains("nvidia") ? "nvidia"
            : name.Contains("amd") && !name.Contains("amd64") ? "amd"
            : name.Contains("arc") ? "intel-arc"
            : name.Contains("intel") ? "intel"
            : "";
        var os = name.Contains("linux") ? "linux"
            : name.Contains("windows") || name.Contains("win64") || name.Contains("win32") ? "windows"
            : "";
        return vendor + "|" + os;
    }

    /// <summary>How many words two asset names share, ignoring version numbers.</summary>
    internal static int AssetAffinity(string candidate, string preferred)
    {
        static HashSet<string> Words(string name) =>
            name.ToLowerInvariant()
                .Split(new[] { '-', '_', '.', ' ', '(', ')', '+', '[', ']' }, StringSplitOptions.RemoveEmptyEntries)
                .Where(w => w.Length > 1 && !w.All(char.IsDigit))
                .ToHashSet();
        var a = Words(candidate);
        var b = Words(preferred);
        return a.Intersect(b).Count();
    }

    private static bool IsZip(string name) =>
        name.EndsWith(".zip", StringComparison.OrdinalIgnoreCase);

    /// <summary>A release on a Forgejo/Gitea host (git.gtahub.st): its API lists the same names
    /// under /api/v1/repos, but there is no /latest and no published digest.</summary>
    private static async Task<ReleaseAsset> ResolveGiteaReleaseAsync(string repo, string glob, string tagGlob,
                                                                     CancellationToken ct)
    {
        using var http = new HttpClient { Timeout = TimeSpan.FromSeconds(25) };
        http.DefaultRequestHeaders.UserAgent.ParseAdd("ViceLauncher/2.3.7");
        http.DefaultRequestHeaders.Accept.ParseAdd("application/json");

        var url = PortReleases.ApiUrl(repo);
        using var response = await http.GetAsync(url, ct);
        if (response.StatusCode == System.Net.HttpStatusCode.NotFound)
            throw new InvalidOperationException("This project or its releases are gone. Nothing was installed.");
        response.EnsureSuccessStatusCode();
        using var doc = JsonDocument.Parse(await response.Content.ReadAsStringAsync(ct));
        if (doc.RootElement.ValueKind != JsonValueKind.Array)
            throw new InvalidOperationException("This host did not return a release list for " + repo + ".");

        var wanted = (tagGlob ?? "").Trim();
        var tags = new List<string>();
        ReleaseAsset? stable = null;
        ReleaseAsset? fallback = null;
        ReleaseAsset? zipStable = null;
        ReleaseAsset? zipFallback = null;
        foreach (var item in doc.RootElement.EnumerateArray())
        {
            if (item.TryGetProperty("draft", out var draft) && draft.ValueKind == JsonValueKind.True) continue;
            var tag = item.TryGetProperty("tag_name", out var tn) ? tn.GetString() ?? "" : "";
            if (tag.Length == 0) continue;
            tags.Add(tag);
            var pre = item.TryGetProperty("prerelease", out var p) && p.ValueKind == JsonValueKind.True;
            if (wanted.Length > 0 && !Hardlinker.GlobMatch(tag, wanted)) continue;

            if (!item.TryGetProperty("assets", out var assets) || assets.ValueKind != JsonValueKind.Array)
                continue;
            var notes = item.TryGetProperty("body", out var rb) ? rb.GetString() ?? "" : "";
            var pageUrl = item.TryGetProperty("html_url", out var rh) ? rh.GetString() ?? "" : "";
            var zips = new List<ReleaseAsset>();
            var matches = new List<ReleaseAsset>();
            foreach (var asset in assets.EnumerateArray())
            {
                var name = asset.TryGetProperty("name", out var an) ? an.GetString() ?? "" : "";
                var address = asset.TryGetProperty("browser_download_url", out var au) ? au.GetString() ?? "" : "";
                if (name.Length == 0 || address.Length == 0) continue;
                var found = new ReleaseAsset(name, address,
                    asset.TryGetProperty("size", out var s) ? s.GetInt64() : 0, tag, null, notes, pageUrl);
                if (IsZip(name)) zips.Add(found);
                if (Hardlinker.GlobMatch(name, glob)) matches.Add(found);
            }
            var full = matches.Where(a => !a.Name.Contains("dropin", StringComparison.OrdinalIgnoreCase)).ToList();
            if (full.Count > 0) matches = full;
            var matched = matches.Count > 0;
            if (matched)
            {
                var found = matches[0];
                if (wanted.Length > 0) return found;
                if (!pre && stable is null) stable = found;
                fallback ??= found;
            }
            // A renamed zip: one zip in the release is the build (#211), kept only if nothing
            // matches the recipe's pattern by name.
            if (!matched && zips.Count == 1)
            {
                if (!pre && zipStable is null) zipStable = zips[0];
                zipFallback ??= zips[0];
            }
            if (wanted.Length == 0 && stable is not null) break;
        }

        var chosen = stable ?? fallback ?? zipStable ?? zipFallback;
        if (chosen is null)
            throw new InvalidOperationException(tags.Count == 0
                ? $"This host returned no releases for {repo}. Try again in a moment."
                : $"No release of {repo} has a file matching \"{glob}\" on its channel. The newest are: "
                  + string.Join(", ", tags.Take(8)) + ".");
        return chosen;
    }

    private static string Megabytes(long bytes) =>
        bytes >= 1024L * 1024 * 1024
            ? $"{bytes / 1024.0 / 1024 / 1024:0.0} GB"
            : $"{bytes / 1024.0 / 1024:0.0} MB";

    private sealed class CallbackProgress : IProgress<int>
    {
        private readonly Action<int> _action;
        public CallbackProgress(Action<int> action) => _action = action;
        public void Report(int value) => _action(value);
    }
}
