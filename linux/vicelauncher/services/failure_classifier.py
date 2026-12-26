"""FailureClassifier: reads an exit code and the output the way a support engineer would.

A crash inside the port (an NTSTATUS access violation, a Rust panic, a SIGSEGV, a Wine page fault)
is not the launcher failing, and must not send the user to the launcher's issue tracker.

Exit codes on Linux:
  * Python reports a child killed by signal N as -N; shells (and Proton scripts) report 128+N.
  * Wine truncates a Windows exit code to its low byte, so 0xC0000005 arrives as 5 under Proton.
    The full 32-bit NTSTATUS table still applies to native runs and to codes read from logs.
"""

from __future__ import annotations

import re
import signal as _signal
from dataclasses import dataclass

ANSI = re.compile(r"\x1B\[[0-9;?]*[A-Za-z]")

PORT, ENVIRONMENT, UNKNOWN = "Port", "Environment", "Unknown"


@dataclass
class FailureInfo:
    kind: str
    reason: str
    explanation: str
    advice: str

    @property
    def offer_issue(self) -> bool:
        return self.kind == UNKNOWN


def strip(text: str) -> str:
    return ANSI.sub("", text or "")


_FRAME = re.compile(r"([\w.\-]+\.dll)\+0x[0-9a-fA-F]+")
_DUMP = re.compile(r'"([^"\r\n]+\.dmp)"')
# The port's own WER handler writes this before exiting; under Wine the path keeps its drive letter.
_CRASH_LOG = re.compile(r"WER\s*-\s*Saving\s+(\S+\.crash\.log)")


def _status(code: int) -> str:
    """The exit status as a reader recognises it: 0x80000003 rather than -2147483645."""
    value = code & 0xFFFFFFFF
    return f"code {value}" if 0 < value < 0x100 else f"0x{value:08X}"


def _port(r, e, a):
    return FailureInfo(PORT, r, e, a)


def _env(r, e, a):
    return FailureInfo(ENVIRONMENT, r, e, a)


NTSTATUS = {
    0xC0000005: lambda: _port(
        "the game crashed with an access violation",
        "The port read or wrote memory it does not own. This happens inside the game: a missing shader, a "
        "renderer path, or running out of video memory. The launcher only starts the process and reads its "
        "output, so it cannot prevent or catch this.",
        "Look for a newer build of the port, and try a different port if it happens again."),
    0xC000001D: lambda: _port(
        "the game used a CPU instruction this PC cannot run",
        "The port was built for a newer instruction set than this processor provides.",
        "Use another build of the port; nothing on the launcher side can change this."),
    0xC0000094: lambda: _port("the game divided by zero",
                              "A calculation inside the port failed. That is a bug in the port.",
                              "Try a newer build of the port."),
    0xC00000FD: lambda: _port("the game ran out of stack",
                              "The port recursed until Windows stopped it. That is a bug in the port.",
                              "Try a newer build of the port."),
    0xC0000374: lambda: _port("the game corrupted its own heap",
                              "The port damaged its memory bookkeeping and Windows terminated it.",
                              "Try a newer build of the port; this is not something the launcher causes."),
    0xC0000409: lambda: _port(
        "the game aborted itself",
        "Windows stopped the port with a fail-fast abort — the same exit code a Rust panic produces. Something "
        "inside the port decided it could not continue.",
        "Try a newer build of the port; its log has the line that stopped it."),
    0xC000041D: lambda: _port("the game threw an exception in a callback and was stopped",
                              "The port reported a fatal error to Windows itself.",
                              "Try a newer build of the port."),
    0xC000007B: lambda: _port("the game binary has the wrong architecture",
                              "The port is a 32-bit or otherwise incompatible binary for this system.",
                              "Use another build of the port."),
    0xC0000135: lambda: _env(
        "a DLL the port needs is missing",
        "Windows could not find a library the port links against, usually the Microsoft Visual C++ x64 runtime.",
        "Under Proton, make sure the port runs with a current Proton (Settings → Proton & compatibility); "
        "Proton bundles the Visual C++ runtime. Natively, install the runtime the port names."),
    0xC0000142: lambda: _env("a DLL failed to start", "A library the port loads could not initialise.",
                             "Try another Proton version in Settings, and reboot if it repeats."),
    0xC0000006: lambda: _env("a file could not be read from disk",
                             "The system hit an I/O error while the game was reading its files.",
                             "Check the drive for errors and verify the game folder."),
    0x80000003: lambda: _port(
        "the game hit a debug break and stopped",
        "The port called a debug break - an assertion, a guard in its own code, or its crash handler deciding it "
        "could not continue. Windows reports that as 0x80000003. Nothing outside the port asked for it.",
        "Try a newer build of the port; the line before the break in the log names what failed."),
    0x80000004: lambda: _port(
        "the game stopped itself on a single-step trap",
        "Windows ended the port on a debug trap it raised itself, usually from its crash handler.",
        "Try a newer build of the port."),
    0xC0000096: lambda: _port(
        "the game tried an instruction Windows does not allow here",
        "The port executed a privileged instruction, which a normal user process cannot do.",
        "Try a newer build of the port."),
    0xC0000602: lambda: _port(
        "the game failed fast",
        "The port's runtime decided it could not continue and asked Windows to end it immediately.",
        "Try a newer build of the port; its log has the line that stopped it."),
    0xC0000017: lambda: _env(
        "the PC ran out of memory",
        "Windows could not give the port any more memory. Close what is running and try again.",
        "Close other games and browsers, keep swap enabled, then launch again."),
    0xC0000139: lambda: _env(
        "a DLL the port needs is the wrong version",
        "A library the port loads was found but does not export what the port expects, usually a mismatched "
        "Visual C++ runtime or an old copy beside the exe.",
        "Try another Proton version in Settings, and remove stray DLLs from the port folder."),
    0xFFFFFFFF: lambda: _env("the port stopped with -1", "The port reported a failure of its own.",
                             "Check the port's log in its folder for the first error line."),
}


def _signal_info(sig: int) -> FailureInfo:
    try:
        name = _signal.Signals(sig).name
    except ValueError:
        name = f"signal {sig}"
    if sig == _signal.SIGSEGV:
        return _port("the game crashed with a segmentation fault (SIGSEGV)",
                     "The port touched memory it does not own and Linux stopped it. This happens inside the game "
                     "or its graphics driver path, not in the launcher.",
                     "Look for a newer build of the port, or try another Proton version in Settings.")
    if sig == _signal.SIGABRT:
        return _port("the game aborted itself (SIGABRT)",
                     "Something inside the port (or a library it loaded) decided it could not continue and called "
                     "abort().", "Try a newer build of the port; its log has the line that stopped it.")
    if sig == _signal.SIGILL:
        return _port("the game used a CPU instruction this PC cannot run (SIGILL)",
                     "The port was built for a newer instruction set than this processor provides.",
                     "Use another build of the port.")
    if sig == _signal.SIGFPE:
        return _port("the game divided by zero (SIGFPE)", "A calculation inside the port failed.",
                     "Try a newer build of the port.")
    if sig == _signal.SIGBUS:
        return _env("the game hit a bus error (SIGBUS)",
                    "A memory-mapped file disappeared or the disk returned an error while the game read it.",
                    "Check the drive and the game folder, and keep the ports folder on a local disk.")
    if sig == _signal.SIGKILL:
        return _env("the game was killed (SIGKILL)",
                    "Something outside the port ended it at once — most often the kernel's out-of-memory killer "
                    "when RAM and swap ran out.",
                    "Close other programs, add swap, or pick a port profile that uses less memory. "
                    "`journalctl -k | grep -i oom` shows whether memory ran out.")
    if sig in (_signal.SIGTERM, _signal.SIGINT, _signal.SIGHUP):
        return _env(f"the game was stopped from outside ({name})",
                    "The process received a request to quit from the system or another program.",
                    "Launch it again; if it keeps happening, check what else is closing it.")
    return _port(f"the game was stopped by {name}",
                 "The process ended on a signal rather than exiting by itself.",
                 "Try a newer build of the port.")


_PROTON_PORT = re.compile(r"Unhandled (page fault|exception)|wine: Unhandled|Assertion .* failed", re.I)
_DLL_MISSING = re.compile(r"err:module:import_dll.*not found|Library \S+ \(which is needed by .*\) not found", re.I)
_VULKAN = re.compile(r"vkCreateInstance|VK_ERROR_[A-Z_]+|vkEnumeratePhysicalDevices|"
                     r"DXVK: No adapters found|Failed to create Vulkan|vkd3d.*(failed|error)|"
                     r"err:vulkan|No Vulkan|ERROR_INCOMPATIBLE_DRIVER", re.I)
_CONTAINER = re.compile(r"pressure-vessel.*(error|failed)|bwrap: |_v2-entry-point.*(error|not found)", re.I)


def classify(exit_code: int, output: str, wine: bool = False) -> FailureInfo:
    """`wine=True` when the port ran through Proton, where Wine truncates NTSTATUS to its low byte."""
    text = strip(output)

    # Whiplash's own check: the Direct3D 12 device cannot run translated shaders (Shader Model 6.6
    # with directly indexed descriptor heaps). It exits with code 3 and says so in one line.
    if "cannot run the translated shaders" in text.lower():
        return _env(
            "this Direct3D 12 cannot run the translated shaders",
            "The port needs Shader Model 6.6 with directly indexed descriptor heaps. Windows 10's own "
            "Direct3D 12 does not provide it (Windows 11 does, or Windows 10 with the Agility SDK beside "
            "the executable). Under Proton it depends on the vkd3d-proton build the Proton version "
            "carries.",
            "On Windows, use Windows 11 or keep the port's D3D12\\D3D12Core.dll beside its exe. On Linux, "
            "try Proton Experimental or a newer Proton, and remember Whiplash asks for a high-end AMD card "
            "and 64 GB of RAM; an integrated GPU is below it.")

    # Windows Application Control blocking cargo's build scripts (reported from a Windows host).
    if "os error 4551" in text.lower() or "application control policy has blocked" in text.lower():
        return _env(
            "Windows blocked the build scripts the port uses",
            "Windows Application Control refused to run the small programs cargo builds for its "
            "dependencies (\"An Application Control policy has blocked this file\", os error 4551). "
            "This is Windows Smart App Control, or a WDAC policy from work or school, and it is not a "
            "problem with the port.",
            "On a personal PC, turn off Smart App Control: Windows Security > App & browser control > "
            "Smart App Control > Off, then press Retry install. On a managed PC the policy is set by IT.")

    # GitHub took the repository down (DMCA): git cannot clone it, whoever asks.
    if "repository unavailable due to dmca" in text.lower() or "dmca" in text.lower() and "takedown" in text.lower():
        return _env(
            "GitHub took this port's repository down (DMCA)",
            "GitHub answered the clone with a 403 and a takedown notice: the repository no longer "
            "exists for anyone. Nothing on this PC is at fault, and retrying the same address cannot "
            "work.",
            "Update ViceLauncher: a newer build may carry a mirror for this port. Otherwise open Tools "
            "and use Change repository link to point it at a copy, or wait for the port to be updated.")

    # The Rust allocator giving up: the process hit the system's commit limit, not a bug.
    if exit_code != 0 and "memory allocation of" in text.lower() and "bytes failed" in text.lower():
        m = re.search(r"memory allocation of (\d+) bytes failed", text)
        amount = f"{int(m.group(1)) // 1024 // 1024} MB" if m else "a block"
        return _port(
            "the port ran out of memory",
            f"The port's allocator asked for {amount} and the system had no commit left, so the runtime "
            "aborted. These ports map tens of gigabytes of title memory; on a machine with little free "
            "commit, or graphics that share the RAM, a small request is what fails first.",
            "Close browsers, overlays and other games, keep swap on, and lower the in-game resolution and "
            "settings. On 16 GB, another port with a smaller memory footprint is the realistic answer.")

    # A Rust panic is the port explaining itself; Windows then reports fail-fast (0xC0000409).
    if exit_code != 0 and ("panicked at" in text.lower() or "rust_backtrace=1" in text.lower()):
        return _port(
            "the port panicked and aborted",
            "The port's own Rust code hit a panic — an unexpected value, a failed check, or memory it could not "
            "allocate — and aborted the process. Windows records an abort as 0xC0000409 (\"fail fast\"), and "
            "Linux as SIGABRT, which is why the exit code looks alarming. It is a bug in the port.",
            "Try a newer build of the port. The line just above the RUST_BACKTRACE note names the panic, and "
            "that port's own issue tracker is the right place to send it.")

    # The port's own archive check, before it starts: it names the game archives that are missing.
    if exit_code != 0 and "of the game's archives are not beside" in text.lower():
        return _port(
            "the port cannot find the game's archives in its folder",
            "Before starting, the port checks that the game's archives sit beside the title exe and stopped "
            "because some of them are missing. The launcher links your game folder into the port at install "
            "time, so either the game folder did not have them then or the port's folder is out of date.",
            "Check your game folder for those files, then use Tools > Check game files > Repair install so "
            "they are linked in. If they are missing from the game folder too, re-extract them from your "
            "download.")

    # A stack of frames, or a minidump being written, puts the fault inside the port's own image.
    # Naming the module and the dump is what its tracker needs, and it is what tells a user this is
    # the game and not the launcher. The Backtrace upload in the same log is that reporter trying to
    # phone home: a blocked upload is a consequence, never the cause.
    if exit_code != 0:
        frame = _FRAME.search(text)
        dump = _DUMP.search(text)
        crash_log = _CRASH_LOG.search(text)
        module = frame.group(1) if frame else ""
        if module.lower().startswith(("kernel32", "ntdll", "kernelbase", "ucrtbase")):
            module = ""
        if module or dump or crash_log:
            where = dump.group(1).replace("\\\\", "\\") if dump else ""
            crash_log_path = crash_log.group(1) if crash_log else ""
            what = (f"The port faulted inside {module}" if module
                    else "The port faulted and its handler wrote a crash report")
            dump_note = (f" Its crash handler saved a minidump at {where}; that file carries the faulting thread."
                         if where else "")
            log_note = (f" It also wrote a crash log at {crash_log_path}." if crash_log_path else "")
            attach = [name for name, present in (("that .dmp", bool(where)),
                                                 ("that crash log", bool(crash_log_path))) if present]
            return _port(
                f"the port crashed inside {module}" if module
                else ("the port crashed and wrote a dump" if where else "the port crashed and wrote a report"),
                what + f", then the process ended with {_status(exit_code)}.{dump_note}{log_note} The Backtrace "
                "upload in the log is that same handler trying to send the report and failing; a blocked upload "
                "is a consequence of the crash, not its cause, and nothing the launcher does runs inside that code.",
                ("Attach " + " and ".join(attach) + " to the port's own issue tracker. " if attach else "")
                + "Try a newer build of the port first. Lowering the resolution and the settings that lean "
                "on video memory is worth a try on a card with little of it.")

    # The port's own crash reporter ran: Backtrace/Breakpad/Crashpad live inside the runtime.
    if exit_code != 0 and ("backtracebreakpad" in text.lower() or "crashpad" in text.lower()
                           or "breakpad" in text.lower() or "minidump written" in text.lower()):
        return _port(
            "the port crashed inside its own runtime",
            "The port's own crash reporter (Backtrace/Breakpad, built into the runtime) wrote its report, then "
            "the process ended with an exception. The crash is inside the port.",
            "Look for the crash report in the port's folder, try a newer build, and send it to that port's tracker.")

    if exit_code != 0:
        if _CONTAINER.search(text):
            return _env("the Steam Linux Runtime container could not start",
                        "pressure-vessel, the container Proton runs in, reported an error before the port started.",
                        "Turn off \"Run Proton inside the Steam Linux Runtime\" in Settings, or verify the runtime "
                        "in Steam (Library → Tools → Steam Linux Runtime → Properties → Verify).")
        if _VULKAN.search(text):
            return _env("Vulkan could not start for Proton",
                        "DXVK/VKD3D need a working Vulkan driver. The output shows Vulkan failing to create a "
                        "device, which is a driver or library setup problem on this PC, not the port.",
                        "Install your GPU's Vulkan driver (NVIDIA: the proprietary driver and its 32/64-bit "
                        "libraries; AMD/Intel: Mesa's Vulkan drivers), then check `vulkaninfo --summary`.")
        if _DLL_MISSING.search(text):
            return _env("a library the port needs is missing",
                        "Wine could not load a DLL or shared library the port links against.",
                        "Try Proton Experimental (Settings → Proton & compatibility); it bundles the most "
                        "runtimes. If the missing file belongs to the port, reinstall the port.")
        if _PROTON_PORT.search(text):
            return _port("the game crashed inside Proton",
                         "Wine reported an unhandled exception or page fault in the port's own code. The "
                         "launcher and Proton started it correctly; the crash happened in the game.",
                         "Look for a newer build of the port, and try another Proton version in Settings.")

    # Signals: Python's -N, or the shell convention 128+N.
    if -64 <= exit_code <= -2:
        return _signal_info(-exit_code)
    if 129 <= exit_code <= 128 + 64:
        try:
            _signal.Signals(exit_code - 128)
            return _signal_info(exit_code - 128)
        except ValueError:
            pass

    code = exit_code & 0xFFFFFFFF
    factory = NTSTATUS.get(code)
    if factory is not None:
        return factory()

    # Xalia is the accessibility layer inside Wine-Mono. It logs "Win32 exception ignored" when a
    # window it watches goes away; that warning is never the reason a run stopped.
    if "xalia" in text.lower() and "win32 exception ignored" in text.lower():
        return _env(
            "the port stopped, and its log ends in a harmless Wine-Mono warning",
            "The last lines are Xalia, the accessibility layer inside Wine-Mono, saying it ignored a "
            "Win32 exception. It is noise: Xalia logs it whenever a window it watches closes. The run "
            "stopped for a reason earlier in the log.",
            "Scroll up in the log to the first error or the last line before the Xalia warning; that is "
            "the cause. If nothing else looks wrong, run the port again with the log open.")

    # Wine/Proton truncates the port's NTSTATUS to its low byte, so an access violation arrives as 5.
    if exit_code == 5 and wine:
        return _port(
            "the game crashed with an access violation",
            "Wine/Proton cut the port's 0xC0000005 access-violation status down to exit code 5. The port "
            "read or wrote memory it does not own: a missing shader, a renderer path, or running out of "
            "video memory. The launcher only starts the process and reads its output, so it cannot "
            "prevent or catch this crash.",
            "Try a newer build of the port, lower the output resolution or upscaling settings, and read "
            "the last error line in the port's log. Another port is a realistic option on a card with "
            "little VRAM.")

    return _unknown(exit_code, text)


def _unknown(exit_code: int, text: str) -> FailureInfo:
    if "panicked at" in text.lower():
        return _port("the port panicked", "The port's own code hit a panic and stopped itself. "
                     "Panics are bugs in the port.", "Try a newer build of the port.")
    code = exit_code & 0xFFFFFFFF
    if 0 < code <= 0xFFFF:
        return _port(f"the game stopped itself with code {code}",
                     "The process ended on its own with a normal exit code; the launcher did not stop it. Ports "
                     "use this for missing files, bad settings or an unhandled error.",
                     "Open the port's log in its folder and read the first error, then try another build.")
    # 0x8000xxxx and 0xC000xxxx are NTSTATUS exception codes: produced by the child, or by the OS because
    # of it. The launcher never returns those, so they are never the launcher's fault.
    if code >= 0x80000000:
        return _port(f"the game was stopped by the system (0x{code:08X})",
                     "The system ended the game process with an exception status. The launcher only starts the "
                     "process and reads its output, so the fault is inside the port or a library it loads.",
                     "Read the first error line in the port's log, then try a newer build of the port.")
    return FailureInfo(UNKNOWN, f"exit code {exit_code} (0x{code:08X})",
                       "The launcher does not recognise this exit code, so it may be its own fault.",
                       "A report with the log below is the fastest way to find out.")


def tail(output: str, lines: int = 20) -> str:
    """Last few meaningful lines, with terminal colour codes removed."""
    kept = [l.rstrip() for l in strip(output).split("\n") if l.strip()]
    return "\n".join(kept[-lines:])


@dataclass
class InstallFailure:
    """An install failure, in the same three parts a launch failure uses."""

    kind: str
    reason: str
    explanation: str
    advice: str

    @property
    def offer_issue(self) -> bool:
        """Only an unrecognised failure is worth a launcher report; the rest name their own cause."""
        return self.kind == UNKNOWN


def install(message: str) -> InstallFailure:
    """Reads an install error and says which side it is on, in words a user can act on."""
    text = strip(message or "")
    low = text.lower()

    # DMCA'd repositories are gone for everyone: say so before the generic 403 rate-limit match.
    if "repository unavailable due to dmca" in low or ("dmca" in low and "takedown" in low):
        return InstallFailure(ENVIRONMENT, "GitHub took this port's repository down (DMCA)",
                              "GitHub answered the clone with a 403 and a takedown notice: the repository "
                              "no longer exists for anyone. Nothing on this PC is at fault, and retrying "
                              "the same address cannot work.",
                              "Update ViceLauncher first: newer builds carry mirrors for removed "
                              "repositories. Otherwise open Tools and use Change repository link to point "
                              "it at a copy, or wait for the port to be updated.")

    if re.search(r"\b(?:http(?: error|/[0-9]+(?:\.[0-9]+)?)?\s+|"
                 r"status code does not indicate success:\s*|requested url returned error:\s*)451(?:\s|:|\.?$)", low):
        return InstallFailure(ENVIRONMENT, "the download is unavailable for legal reasons (HTTP 451)",
                              "A service handling the download reported a legal restriction. The code alone does not say who blocked it.",
                              "Check the notice from the service or the project for details. Reinstalling ViceLauncher will not help.")

    if "rate limit" in low or "403" in text:
        return InstallFailure(ENVIRONMENT, "GitHub's hourly limit was reached",
                              "GitHub allows a limited number of requests per hour from one connection. "
                              "The install stopped before anything was placed.",
                              "Wait until the limit resets, usually within an hour, then press Retry install.")

    if any(x in low for x in ("ssl", "tls", "handshake", "certificate")):
        return InstallFailure(ENVIRONMENT, "the secure connection to GitHub was interrupted",
                              "Something between this PC and GitHub ended or rewrote the TLS handshake: a "
                              "proxy, a VPN, or a filter that inspects HTTPS.",
                              "Allow github.com in that tool, then press Retry install.")

    if any(x in low for x in ("checksum", "sha-256", "did not match")):
        return InstallFailure(ENVIRONMENT, "the download did not match its published checksum",
                              "The file arrived but was not the file GitHub published for it, so it was "
                              "deleted before anything was unpacked. A proxy or a cache that rewrites "
                              "downloads does this.",
                              "Press Retry install. If it happens twice, allow github.com in your antivirus "
                              "or proxy first.")

    if any(x in low for x in ("no space", "not enough space", "enospc", "disk full")):
        return InstallFailure(ENVIRONMENT, "the drive ran out of space",
                              "A source build needs about 15 GB free before it links, and the ports folder "
                              "has less.",
                              "Free space on the drive that holds the ports folder, or move the ports folder "
                              "in Settings.")

    if "no such file" in low and ("cargo" in low or "rustc" in low or "git" in low):
        return InstallFailure(ENVIRONMENT, "a build tool is missing",
                              "The build needs a tool that is not on this PC or not on the launcher's path.",
                              "Install the tool named above, then press Retry install. Rust and git are "
                              "installed by the launcher when a port needs them.")

    if "too long" in low or ("path" in low and "length" in low):
        return InstallFailure(ENVIRONMENT, "a file path is too long for this folder",
                              "The port's folder nested deeper than the filesystem allows.",
                              "Move the ports folder closer to the drive root and press Retry install.")

    if any(x in low for x in ("corrupt", "crc", "unexpected end of archive")):
        return InstallFailure(ENVIRONMENT, "the downloaded archive was damaged",
                              "The archive unpacked only partly, so the install stopped before placing it.",
                              "Press Retry install; the launcher deletes the bad archive first.")

    if "404" in text or "taken down" in low or "no downloadable files" in low:
        return InstallFailure(PORT, "the project or its release is gone",
                              "The repository or its latest release no longer exists. Projects in this scene "
                              "are removed regularly.",
                              "Look for another build of the same project, or another port on the board.")

    if any(x in low for x in ("network", "timed out", "connection", "sending the request",
                              "underlying connection", "ssl", "name or service", "no such host")):
        return InstallFailure(ENVIRONMENT, "the download could not reach GitHub",
                              "The connection failed or was blocked before any file arrived.",
                              "Check the network, a proxy or a firewall, then press Retry install.")

    if any(x in low for x in ("denied", "read-only", "permission")):
        return InstallFailure(ENVIRONMENT, "a file or folder could not be written",
                              "The drive refused a write: permissions, free space, or a file in use.",
                              "Check free space and that the ports folder is writable, then press Retry install.")

    return InstallFailure(UNKNOWN, "the install failed unexpectedly",
                          "The launcher does not recognise this error, so a report with the log is the "
                          "fastest way to find out.",
                          "A prefilled report is ready.")

