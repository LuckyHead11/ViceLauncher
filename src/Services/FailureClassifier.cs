using System;
using System.Collections.Generic;
using System.Linq;
using System.Text.RegularExpressions;

namespace ViceLauncher.Services;

public enum FailureKind
{
    /// <summary>Inside the port: a crash, a panic, a missing shader, a self-exit.</summary>
    Port,

    /// <summary>Missing runtime or a damaged file: fixable here, never a launcher report.</summary>
    Environment,

    /// <summary>We do not know, so the issue dialog stays available.</summary>
    Unknown
}

public sealed record FailureInfo(FailureKind Kind, string Reason, string Explanation, string Advice)
{
    public bool OfferIssue => Kind == FailureKind.Unknown;

    /// <summary>A missing DLL is almost always the Visual C++ runtime, which the launcher can supply.</summary>
    public bool NeedsVcRuntime { get; init; }
}

/// <summary>
/// Reads a process exit code the way a support engineer would: 0xC0000005 is the game dying,
/// not the launcher failing. Those cases must not send the user to the launcher's issue tracker.
/// </summary>
public static class FailureClassifier
{
    private static readonly Regex Ansi = new(@"\x1B\[[0-9;?]*[A-Za-z]", RegexOptions.Compiled);

    public static string Strip(string text) => Ansi.Replace(text, "");

    public static FailureInfo Classify(int exitCode, string output)
    {
        var code = unchecked((uint)exitCode);
        var text = Strip(output);

        // Whiplash's own check: this Direct3D 12 cannot run the translated shaders (SM 6.6 with
        // directly indexed descriptor heaps); it exits with code 3 and prints one line.
        if (text.Contains("cannot run the translated shaders", StringComparison.OrdinalIgnoreCase))
        {
            return Environment("this Direct3D 12 cannot run the translated shaders",
                "The port needs Shader Model 6.6 with directly indexed descriptor heaps. Windows 10's " +
                "own Direct3D 12 does not provide it (Windows 11 does, or Windows 10 with the Agility " +
                "SDK beside the executable). Under Proton it depends on the vkd3d-proton build the " +
                "Proton version carries.",
                "On Windows, use Windows 11 or keep the port's D3D12\\D3D12Core.dll beside its exe. On " +
                "Linux, try Proton Experimental or a newer Proton; Whiplash also asks for a high-end AMD " +
                "card and 64 GB of RAM, and an integrated GPU is below it.");
        }

        // Windows Application Control (Smart App Control, or a WDAC policy) refuses to start the
        // build scripts cargo generates; the build never reaches the port's own code.
        if (text.Contains("os error 4551", StringComparison.OrdinalIgnoreCase) ||
            text.Contains("Application Control policy has blocked", StringComparison.OrdinalIgnoreCase))
        {
            return Environment("Windows blocked the build scripts the port uses",
                "Windows Application Control refused to run the small programs cargo builds for its " +
                "dependencies (\"An Application Control policy has blocked this file\", os error 4551). " +
                "This is Windows Smart App Control, or a WDAC policy from work or school, and it is not " +
                "a problem with the port. The same block happens for any Rust project built here.",
                "On a personal PC, turn off Smart App Control: Windows Security > App & browser control > " +
                "Smart App Control > Off, then press Retry install. Windows cannot turn it back on without " +
                "resetting the PC, so this is a deliberate choice. On a managed PC the WDAC policy is set " +
                "by IT; a source build will not work until it is changed.");
        }

        // GitHub took the repository down (DMCA): the clone cannot work, whoever runs it.
        if (text.Contains("Repository unavailable due to DMCA", StringComparison.OrdinalIgnoreCase) ||
            (text.Contains("DMCA", StringComparison.OrdinalIgnoreCase) &&
             text.Contains("takedown", StringComparison.OrdinalIgnoreCase)))
        {
            return Environment("GitHub took this port's repository down (DMCA)",
                "GitHub answered the clone with a 403 and a takedown notice: the repository no longer " +
                "exists for anyone. Nothing on this PC is at fault, and retrying the same address " +
                "cannot work.",
                "Update ViceLauncher: a newer build may carry a mirror for this port. Otherwise open " +
                "Tools and use Change repository link to point it at a copy, or wait for the port to be " +
                "updated.");
        }

        // "memory allocation of N bytes failed" is the Rust allocator giving up: the process hit the
        // system's commit limit, not a bug in a single allocation. These ports map tens of GB.
        if (code != 0 && text.Contains("memory allocation of", StringComparison.OrdinalIgnoreCase) &&
            text.Contains("bytes failed", StringComparison.OrdinalIgnoreCase))
        {
            var asked = Regex.Match(text, @"memory allocation of (\d+) bytes failed");
            var amount = asked.Success ? $"{long.Parse(asked.Groups[1].Value) / 1024 / 1024} MB" : "a block";
            return Port("the port ran out of memory",
                $"The port's allocator asked for {amount} and Windows had no commit left to give it, so the " +
                "runtime aborted. These ports map tens of gigabytes of title memory, and on a machine whose " +
                "graphics share the system RAM, or one with little free commit, a small request is what fails " +
                "first. The game was already running for a while, so this is pressure building up, not a " +
                "startup problem.",
                "Close browsers, overlays and other games, keep the Windows page file system-managed (and " +
                "large), and lower the in-game resolution and settings. On 16 GB or an integrated GPU, another " +
                "port with a smaller memory footprint is the realistic answer.");
        }

        // A Rust panic is the port explaining itself; Windows then reports fail-fast (0xC0000409),
        // which reads like a security error but is just how an aborted Rust process ends.
        if (code != 0 &&
            (text.Contains("panicked at", StringComparison.OrdinalIgnoreCase) ||
             text.Contains("RUST_BACKTRACE=1", StringComparison.OrdinalIgnoreCase)))
        {
            return Port("the port panicked and aborted",
                "The port's own Rust code hit a panic — an unexpected value, a failed check, or memory it " +
                "could not allocate — and aborted the process. Windows records an abort as 0xC0000409 " +
                "(\"fail fast\"), which is why the exit code looks like a security error. It is a bug in the port.",
                "Try a newer build of the port. The line just above the RUST_BACKTRACE note names the panic, " +
                "and that port's own issue tracker is the right place to send it.");
        }

        // The port's own archive check, before it starts: it names the game archives that are not
        // beside the title exe, which is almost always a file problem rather than a port bug.
        if (text.Contains("of the game's archives are not beside", StringComparison.OrdinalIgnoreCase))
        {
            var listed = text;
            var colon = listed.IndexOf("not beside", StringComparison.OrdinalIgnoreCase);
            if (colon >= 0 && listed.IndexOf(':', colon) is var end && end >= 0)
                listed = listed[(end + 1)..].Split('\n')[0].Trim();
            return Port("the port cannot find the game's archives in its folder",
                "Before starting, the port checks that the game's archives sit beside the title exe and " +
                "stopped because " + (listed.Length > 0 ? listed : "some of them") + " are missing. The " +
                "launcher links your game folder into the port when it installs, so this means the game " +
                "folder did not have them then, or the port's folder is out of date. Antivirus often " +
                "quarantines parts of a repack, which looks exactly like this.",
                "Check your game folder for those files (Windows Security > Protection history shows " +
                "quarantined items), then use Tools > Check game files > Repair install so they are linked " +
                "in. If they are missing from the game folder too, re-extract them from your download.");
        }

        // A stack of frames, or a minidump being written, puts the fault inside the port's own image.
        // Naming the module and the dump is what its tracker needs, and it is what tells a user this
        // is the game and not the launcher. The Backtrace upload in the same log is that reporter
        // trying to phone home: a blocked upload is a consequence, never the cause.
        if (code != 0)
        {
            var frame = Regex.Match(text, @"([\w.\-]+\.dll)\+0x[0-9a-fA-F]+");
            var dump = Regex.Match(text, @"""([^""\r\n]+\.dmp)""");
            // The port's own WER handler writes this before it exits; on Linux it is the same line
            // inside a Wine drive letter, so the path is quoted exactly as it appears.
            var crashLog = Regex.Match(text, @"WER\s*-\s*Saving\s+(\S+\.crash\.log)");
            var module = frame.Success ? frame.Groups[1].Value : "";
            if (module.StartsWith("kernel32", StringComparison.OrdinalIgnoreCase) ||
                module.StartsWith("ntdll", StringComparison.OrdinalIgnoreCase) ||
                module.StartsWith("kernelbase", StringComparison.OrdinalIgnoreCase) ||
                module.StartsWith("ucrtbase", StringComparison.OrdinalIgnoreCase))
                module = "";

            if (module.Length > 0 || dump.Success || crashLog.Success)
            {
                var where = dump.Success ? dump.Groups[1].Value.Replace("\\\\", "\\") : "";
                var crashLogPath = crashLog.Success ? crashLog.Groups[1].Value : "";
                var what = module.Length > 0
                    ? $"The port faulted inside {module}"
                    : "The port faulted and its handler wrote a crash report";
                var dumpNote = where.Length > 0
                    ? $" Its crash handler saved a minidump at {where}; that file carries the faulting thread."
                    : "";
                var logNote = crashLogPath.Length > 0
                    ? $" It also wrote a crash log at {crashLogPath}."
                    : "";

                var attach = new List<string>();
                if (where.Length > 0) attach.Add("that .dmp");
                if (crashLogPath.Length > 0) attach.Add("that crash log");

                return Port(module.Length > 0
                        ? $"the port crashed inside {module}"
                        : where.Length > 0 ? "the port crashed and wrote a dump" : "the port crashed and wrote a report",
                    what + $", then the process ended with {Status(code)}.{dumpNote}{logNote} The Backtrace upload " +
                    "in the log is that same handler trying to send the report and failing; a blocked upload is a " +
                    "consequence of the crash, not its cause, and nothing the launcher does runs inside that code.",
                    (attach.Count > 0
                        ? "Attach " + string.Join(" and ", attach) + " to the port's own issue tracker. "
                        : "")
                    + "Try a newer build of the port first. Lowering the resolution and the settings that lean "
                    + "on video memory is worth a try on a card with little of it.");
            }
        }

        // The port's own crash reporter ran. Backtrace/Breakpad/Crashpad live inside the runtime, so
        // whatever the process did next, the crash had already happened inside the port.
        if (code != 0 &&
            (text.Contains("BacktraceBreakpad", StringComparison.OrdinalIgnoreCase) ||
             text.Contains("Crashpad", StringComparison.OrdinalIgnoreCase) ||
             text.Contains("Breakpad", StringComparison.OrdinalIgnoreCase) ||
             text.Contains("minidump written", StringComparison.OrdinalIgnoreCase)))
        {
            return Port("the port crashed inside its own runtime",
                "The port's own crash reporter (Backtrace/Breakpad, built into the runtime) wrote its report, " +
                "then Windows ended the process with an exception status. The crash is inside the port.",
                "Look for the crash report in the port's folder, try a newer build, and send it to that port's " +
                "own tracker.");
        }

        // NTSTATUS 0x80000003 is a debug break: the port's own assertion, guard or crash handler asked
        // Windows to stop it. It looks exotic but it is still the game stopping itself.
        if (code == 0x80000003 || code == 0x80000004)
        {
            return Port("the game hit a debug break and stopped",
                "The port called a debug break - an assertion, a guard in its own code, or its crash handler " +
                "deciding it could not continue. Windows reports that as 0x80000003. Nothing outside the port " +
                "asked for it.",
                "Try a newer build of the port. The line just before the break in the log names what failed; " +
                "the port's own tracker is the right place for it.");
        }

        var info = code switch
        {            0xC0000005 => Port("the game crashed with an access violation",
                "The port read or wrote memory it does not own. This happens inside the game: a missing " +
                "shader, a renderer path, or running out of video memory. The launcher only starts the " +
                "process and reads its output, so it cannot prevent or catch this.",
                "Look for a newer build of the port, and try a different port if it happens again."),

            0xC000001D => Port("the game used a CPU instruction this PC cannot run",
                "The port was built for a newer instruction set than this processor provides.",
                "Use another build of the port; nothing on the launcher side can change this."),

            0xC0000094 => Port("the game divided by zero",
                "A calculation inside the port failed. That is a bug in the port.",
                "Try a newer build of the port."),

            0xC00000FD => Port("the game ran out of stack",
                "The port recursed until Windows stopped it. That is a bug in the port.",
                "Try a newer build of the port."),

            0xC0000096 => Port("the game tried an instruction Windows does not allow here",
                "The port executed a privileged instruction, which a normal user process cannot do.",
                "Try a newer build of the port."),

            0xC0000602 => Port("the game failed fast",
                "The port's runtime decided it could not continue and asked Windows to end it immediately.",
                "Try a newer build of the port; its log has the line that stopped it."),

            0xC0000017 => Environment("the PC ran out of memory",
                "Windows could not give the port any more memory. Close what is running and try again.",
                "Close other games and browsers, check the page file is system-managed, then launch again."),

            0xC0000139 => Environment("a DLL the port needs is the wrong version",
                "A library the port loads was found but does not export what the port expects, usually a " +
                "mismatched Visual C++ runtime or an old copy beside the exe.",
                "Install the Visual C++ x64 redistributable and remove stray DLLs from the port folder."),

            0xC0000374 => Port("the game corrupted its own heap",
                "The port damaged its memory bookkeeping and Windows terminated it.",
                "Try a newer build of the port; this is not something the launcher causes."),

            0xC0000409 => Port("the game aborted itself",
                "Windows stopped the port with a fail-fast abort — the same exit code a Rust panic " +
                "produces. Something inside the port decided it could not continue.",
                "Try a newer build of the port; its log has the line that stopped it."),

            0xC000041D => Port("the game threw an exception in a callback and was stopped",
                "The port reported a fatal error to Windows itself.",
                "Try a newer build of the port."),

            0xC000007B => Port("the game binary has the wrong architecture",
                "The port is a 32-bit or otherwise incompatible binary for this system.",
                "Use another build of the port."),

            0xC0000135 => Environment("a DLL the port needs is missing",
                "Windows could not find a library the port links against, usually the Microsoft " +
                "Visual C++ x64 runtime.",
                "Install the Visual C++ x64 redistributable from aka.ms/vs/17/release/vc_redist.x64.exe, then launch again.")
                with { NeedsVcRuntime = true },

            0xC0000142 => Environment("a DLL failed to start",
                "A library the port loads could not initialise.",
                "Install the Visual C++ x64 redistributable and reboot if it repeats.")
                with { NeedsVcRuntime = true },

            0xC0000006 => Environment("a file could not be read from disk",
                "Windows hit an I/O error while the game was reading its files.",
                "Check the drive for errors and verify the game folder."),

            0xFFFFFFFF => Environment("the port stopped with -1",
                "The port reported a failure of its own.",
                "Check the port's log in its folder for the first error line."),

            _ when text.Contains("Xalia", StringComparison.OrdinalIgnoreCase)
                   && text.Contains("Win32 exception ignored", StringComparison.OrdinalIgnoreCase) =>
                Environment("the port stopped, and its log ends in a harmless Wine-Mono warning",
                    "The last lines are Xalia, the accessibility layer inside Wine-Mono, saying it ignored " +
                    "a Win32 exception. It is noise: Xalia logs it whenever a window it watches closes. " +
                    "The run stopped for a reason earlier in the log.",
                    "Scroll up in the log to the first error or the last line before the Xalia warning; " +
                    "that is the cause. If nothing else looks wrong, run the port again with the log open."),

            _ => Unknown(exitCode, text)
        };

        return info;
    }

    public static FailureInfo ClassifyInstall(string message)
    {
        var text = Strip(message ?? "");

        // GitHub took the repository down (DMCA): the clone cannot work, whoever runs it. Check this
        // before the generic 403 rate-limit text: the takedown response itself says 403.
        if (text.Contains("Repository unavailable due to DMCA", StringComparison.OrdinalIgnoreCase) ||
            (text.Contains("DMCA", StringComparison.OrdinalIgnoreCase) &&
             text.Contains("takedown", StringComparison.OrdinalIgnoreCase)))
            return Environment("GitHub took this port's repository down (DMCA)",
                "GitHub answered the clone with a 403 and a takedown notice: the repository no longer " +
                "exists for anyone. Nothing on this PC is at fault, and retrying the same address " +
                "cannot work.",
                "Update ViceLauncher first: newer builds carry mirrors for removed repositories. " +
                "Otherwise open Tools and use Change repository link to point it at a copy, or wait " +
                "for the port to be updated.");

        // HTTP 451 can come from an intermediary. Only name the restriction here.
        if (Regex.IsMatch(text,
            @"\b(?:HTTP(?: Error|/[0-9]+(?:\.[0-9]+)?)?\s+|" +
            @"status code does not indicate success:\s*|requested URL returned error:\s*)451(?:\s|:|\.?$)",
            RegexOptions.IgnoreCase | RegexOptions.CultureInvariant))
            return Environment("the download is unavailable for legal reasons (HTTP 451)",
                "A service handling the download reported a legal restriction. The code alone does not say who blocked it.",
                "Check the notice from the service or the project for details. Reinstalling ViceLauncher will not help.");

        if (text.Contains("rate limit", StringComparison.OrdinalIgnoreCase) ||
            text.Contains("403", StringComparison.Ordinal))
            return Environment("GitHub's hourly limit was reached",
                "GitHub allows a limited number of requests per hour from one connection. The install " +
                "stopped before anything was placed.",
                "Wait until the limit resets — usually within an hour — then press Retry install.");

        // A TLS inspection proxy or an antivirus that breaks the handshake: the update checker has
        // this text too, and an install should read the same way.
        if (text.Contains("SSL", StringComparison.OrdinalIgnoreCase) ||
            text.Contains("TLS", StringComparison.OrdinalIgnoreCase) ||
            text.Contains("handshake", StringComparison.OrdinalIgnoreCase) ||
            text.Contains("certificate", StringComparison.OrdinalIgnoreCase))
            return Environment("the secure connection to GitHub was interrupted",
                "Something between this PC and GitHub ended or rewrote the TLS handshake: an antivirus " +
                "that inspects HTTPS, a corporate proxy, or a VPN.",
                "Allow github.com in that tool, or turn off HTTPS scanning for it, then press Retry install.");

        if (text.Contains("checksum", StringComparison.OrdinalIgnoreCase) ||
            text.Contains("SHA-256", StringComparison.OrdinalIgnoreCase) ||
            text.Contains("did not match", StringComparison.OrdinalIgnoreCase))
            return Environment("the download did not match its published checksum",
                "The file arrived but was not the file GitHub published for it, so it was deleted before " +
                "anything was unpacked. A proxy or a cache that rewrites downloads does this.",
                "Press Retry install. If it happens twice, allow github.com in your antivirus or proxy first.");

        if (text.Contains("no space", StringComparison.OrdinalIgnoreCase) ||
            text.Contains("not enough space", StringComparison.OrdinalIgnoreCase) ||
            text.Contains("0x80070070", StringComparison.OrdinalIgnoreCase) ||
            text.Contains("disk full", StringComparison.OrdinalIgnoreCase))
            return Environment("the drive ran out of space",
                "A source build needs about 15 GB free before it links, and the ports folder has less.",
                "Free space on the drive that holds the ports folder, or move the ports folder in Settings.");

        if (text.Contains("too long", StringComparison.OrdinalIgnoreCase) ||
            text.Contains("path", StringComparison.OrdinalIgnoreCase) && text.Contains("length", StringComparison.OrdinalIgnoreCase))
            return Environment("a file path is too long for this folder",
                "The port's folder nested deeper than Windows can address. Long paths are enabled in the " +
                "launcher's own manifest, but a port that copies its own tree can still exceed the limit.",
                "Move the ports folder closer to the drive root (for example D:\\Ports) and press Retry install.");

        if (text.Contains("corrupt", StringComparison.OrdinalIgnoreCase) ||
            text.Contains("CRC", StringComparison.Ordinal) ||
            text.Contains("unexpected end of archive", StringComparison.OrdinalIgnoreCase))
            return Environment("the downloaded archive was damaged",
                "The archive unpacked only partly, so the install stopped before placing it.",
                "Press Retry install; the launcher deletes the bad archive first.");

        if (text.Contains("404", StringComparison.Ordinal) ||
            text.Contains("taken down", StringComparison.OrdinalIgnoreCase) ||
            text.Contains("no downloadable files", StringComparison.OrdinalIgnoreCase))
            return Port("the project or its release is gone",
                "The repository or its latest release no longer exists. Projects in this scene are " +
                "removed regularly.",
                "Look for another build of the same project, or another port on the board.");

        if (text.Contains("network", StringComparison.OrdinalIgnoreCase) ||
            text.Contains("timed out", StringComparison.OrdinalIgnoreCase) ||
            text.Contains("connection", StringComparison.OrdinalIgnoreCase) ||
            text.Contains("sending the request", StringComparison.OrdinalIgnoreCase) ||
            text.Contains("underlying connection", StringComparison.OrdinalIgnoreCase) ||
            text.Contains("ssl", StringComparison.OrdinalIgnoreCase) ||
            text.Contains("name or service", StringComparison.OrdinalIgnoreCase) ||
            text.Contains("no such host", StringComparison.OrdinalIgnoreCase))
            return Environment("the download could not reach GitHub",
                "The connection failed or was blocked before any file arrived.",
                "Check the network, a proxy or a firewall, then press Retry install.");

        if (text.Contains("automatically", StringComparison.OrdinalIgnoreCase) &&
            (text.Contains("git", StringComparison.OrdinalIgnoreCase) ||
             text.Contains("rust", StringComparison.OrdinalIgnoreCase)))
            return Environment("a build tool could not be installed",
                "The launcher installs git and Rust itself, and that step failed.",
                "Install the named tool once by hand, then press Retry install.");

        if (text.Contains("denied", StringComparison.OrdinalIgnoreCase) ||
            text.Contains("disk", StringComparison.OrdinalIgnoreCase) ||
            text.Contains("space", StringComparison.OrdinalIgnoreCase))
            return Environment("a file or folder could not be written",
                "The drive refused a write: permissions, free space or a file in use.",
                "Check free space and that the ports folder is writable, then retry.");

        return new FailureInfo(FailureKind.Unknown, "the install failed unexpectedly",
            "The launcher does not recognise this error, so a report with the log may be the fastest way to find out.",
            "A prefilled report is ready.");
    }

    private static FailureInfo Unknown(int exitCode, string text)
    {
        if (text.Contains("panicked at", StringComparison.OrdinalIgnoreCase))
            return Port("the port panicked",
                "The port's own code hit a panic and stopped itself. Panics are bugs in the port.",
                "Try a newer build of the port.");

        var code = unchecked((uint)exitCode);
        if (code is > 0 and <= 0xFFFF)
            return Port($"the game stopped itself with code {code}",
                "The process ended on its own with a normal exit code; the launcher did not stop it. " +
                "Ports use this for missing files, bad settings or an unhandled error.",
                "Open the port's log in its folder and read the first error, then try another build.");

        // Windows writes how a process died into the top half of the code: 0x8000xxxx and 0xC000xxxx
        // are NTSTATUS exception codes, produced by the child or by the OS because of it. The launcher
        // never returns those, so they can never be the launcher's fault.
        if (code >= 0x80000000)
            return Port($"the game was stopped by Windows (0x{code:X8})",
                "Windows ended the game process with an exception status. The launcher only starts the " +
                "process and reads its output, so the fault is inside the port or a library it loads.",
                "Read the first error line in the port's log, then try a newer build of the port.");

        return new FailureInfo(FailureKind.Unknown, $"exit code {exitCode} (0x{code:X8})",
            "The launcher does not recognise this exit code, so it may be its own fault.",
            "A report with the log below is the fastest way to find out.");
    }

    /// <summary>The exit status as a reader recognises it: 0x80000003 rather than -2147483645.</summary>
    private static string Status(uint code) => code < 0x100 && code != 0
        ? "code " + code
        : "0x" + code.ToString("X8");

    private static FailureInfo Port(string reason, string explanation, string advice) =>
        new(FailureKind.Port, reason, explanation, advice);

    private static FailureInfo Environment(string reason, string explanation, string advice) =>
        new(FailureKind.Environment, reason, explanation, advice);

    /// <summary>Last few meaningful lines, with terminal colour codes removed.</summary>
    public static string Tail(string output, int lines = 20) =>
        string.Join("\n", Strip(output)
            .Split('\n')
            .Select(l => l.TrimEnd())
            .Where(l => l.Trim().Length > 0)
            .TakeLast(lines));
}
