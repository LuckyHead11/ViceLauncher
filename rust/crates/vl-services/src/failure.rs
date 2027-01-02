//! Failure classification, history, sanitized issue reports and diagnostics bundles,
//! ported from the WPF client's FailureClassifier, FailureHistory and ErrorReporter.

use crate::score::Rig;
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use vl_core::settings::Settings;

const ISSUE_REPO: &str = "LuckyHead11/ViceLauncher";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FailureKind {
    Port,
    Environment,
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FailureInfo {
    pub kind: FailureKind,
    pub reason: String,
    pub explanation: String,
    pub advice: String,
    pub needs_vc_runtime: bool,
}

impl FailureInfo {
    pub fn offer_issue(&self) -> bool {
        self.kind == FailureKind::Unknown
    }
}

fn port(
    reason: impl Into<String>,
    explanation: impl Into<String>,
    advice: impl Into<String>,
) -> FailureInfo {
    FailureInfo {
        kind: FailureKind::Port,
        reason: reason.into(),
        explanation: explanation.into(),
        advice: advice.into(),
        needs_vc_runtime: false,
    }
}

fn env(
    reason: impl Into<String>,
    explanation: impl Into<String>,
    advice: impl Into<String>,
) -> FailureInfo {
    FailureInfo {
        kind: FailureKind::Environment,
        reason: reason.into(),
        explanation: explanation.into(),
        advice: advice.into(),
        needs_vc_runtime: false,
    }
}

/// Removes terminal colour escapes.
pub fn strip(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\x1b' && chars.peek() == Some(&'[') {
            chars.next();
            while let Some(&next) = chars.peek() {
                chars.next();
                if next.is_ascii_alphabetic() {
                    break;
                }
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// Last few meaningful lines, with terminal colour codes removed.
/// Ends every message about a game folder that has to be chosen again. Nothing to report then.
pub const CHECK_GAME_FOLDER: &str =
    "Open Settings and pick the folder that holds game_scarlett_master.exe and the .rpf files.";

pub fn tail(output: &str, lines: usize) -> String {
    let cleaned = strip(output);
    let all: Vec<&str> = cleaned
        .split('\n')
        .map(|line| line.trim_end())
        .filter(|line| !line.trim().is_empty())
        .collect();
    all[all.len().saturating_sub(lines)..].join("\n")
}

/// The part of a log that explains a crash, in at most `max` bytes: the lines around the first
/// error, then the end. The end alone is mostly the port's crash reporter listing its own upload.
pub fn crash_lines(output: &str, max: usize) -> String {
    const REPORTER: [&str; 5] = [
        "http_upload.cc",
        "WER - ",
        "BacktraceBreakpad:",
        "submit.backtrace.io",
        "Payload size:",
    ];
    const ERRORS: [&str; 4] = [
        "unhandled exception",
        "panicked at",
        "fatal error",
        "device removed",
    ];
    let cleaned = strip(output);
    let lines: Vec<&str> = cleaned
        .lines()
        .map(str::trim_end)
        .filter(|line| !line.trim().is_empty())
        .filter(|line| !REPORTER.iter().any(|sign| line.contains(sign)))
        .collect();
    let size = |lines: &[&str]| lines.iter().map(|line| line.len() + 1).sum::<usize>();
    // Whole lines from the end that fit.
    let last = |lines: &[&str], room: usize| {
        let mut used = 0;
        let fit = lines
            .iter()
            .rev()
            .take_while(|line| {
                used += line.len() + 1;
                used <= room
            })
            .count();
        lines.len() - fit
    };
    if size(&lines) <= max {
        return lines.join("\n");
    }
    let first = lines
        .iter()
        .position(|line| ERRORS.iter().any(|sign| contains_ci(line, sign)));
    let Some(first) = first else {
        return lines[last(&lines, max)..].join("\n");
    };
    let start = last(&lines[..first], max / 4);
    let mut used = 0;
    let end = start
        + lines[start..]
            .iter()
            .take_while(|line| {
                used += line.len() + 1;
                used <= max * 2 / 3
            })
            .count();
    let rest = &lines[end..];
    let room = max.saturating_sub(size(&lines[start..end]) + 8);
    let mut out = lines[start..end].to_vec();
    let from = last(rest, room);
    if from > 0 {
        out.push("[...]");
    }
    out.extend(&rest[from..]);
    out.join("\n")
}

fn status_text(code: u32) -> String {
    if code < 0x100 && code != 0 {
        format!("code {code}")
    } else {
        format!("0x{code:08X}")
    }
}

fn contains_ci(text: &str, needle: &str) -> bool {
    text.to_ascii_lowercase()
        .contains(&needle.to_ascii_lowercase())
}

fn find_module_frame(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index].is_ascii_alphanumeric() || matches!(bytes[index], b'.' | b'_' | b'-') {
            let start = index;
            while index < bytes.len()
                && (bytes[index].is_ascii_alphanumeric()
                    || matches!(bytes[index], b'.' | b'_' | b'-'))
            {
                index += 1;
            }
            let word = &text[start..index];
            if word.to_ascii_lowercase().ends_with(".dll")
                && text[index..].starts_with("+0x")
                && text[index + 3..]
                    .chars()
                    .next()
                    .is_some_and(|c| c.is_ascii_hexdigit())
            {
                return Some(word.to_owned());
            }
        } else {
            index += 1;
        }
    }
    None
}

fn find_quoted_dump(text: &str) -> Option<String> {
    let mut rest = text;
    while let Some(start) = rest.find('"') {
        let after = &rest[start + 1..];
        let Some(end) = after.find('"') else { break };
        let inner = &after[..end];
        if inner.to_ascii_lowercase().ends_with(".dmp") && !inner.contains(['\r', '\n']) {
            return Some(inner.replace("\\\\", "\\"));
        }
        rest = &after[end + 1..];
    }
    None
}

fn find_crash_log(text: &str) -> Option<String> {
    let lower = text.to_ascii_lowercase();
    let marker = "wer - saving ";
    let mut from = 0;
    while let Some(pos) = lower[from..].find(marker) {
        let start = from + pos + marker.len();
        let rest = &text[start..];
        let end = rest.find(|c: char| c.is_whitespace()).unwrap_or(rest.len());
        let candidate = &rest[..end];
        if candidate.to_ascii_lowercase().ends_with(".crash.log") {
            return Some(candidate.to_owned());
        }
        from = start + 1;
    }
    None
}

/// Why Linux ended the game (`_signal_info` in the Python client).
#[cfg(unix)]
fn signal_failure(signal: i32) -> FailureInfo {
    match signal {
        11 => port(
            "the game crashed with a segmentation fault (SIGSEGV)",
            "The port touched memory it does not own and Linux stopped it. This happens inside the game or its graphics driver path, not in the launcher.",
            "Look for a newer build of the port, or try another Proton version in Settings.",
        ),
        6 => port(
            "the game aborted itself (SIGABRT)",
            "Something inside the port (or a library it loaded) decided it could not continue and called abort().",
            "Try a newer build of the port; its log has the line that stopped it.",
        ),
        4 => port(
            "the game used a CPU instruction this PC cannot run (SIGILL)",
            "The port was built for a newer instruction set than this processor provides.",
            "Use another build of the port.",
        ),
        8 => port(
            "the game divided by zero (SIGFPE)",
            "A calculation inside the port failed.",
            "Try a newer build of the port.",
        ),
        7 => env(
            "the game hit a bus error (SIGBUS)",
            "A memory-mapped file disappeared or the disk returned an error while the game read it.",
            "Check the drive and the game folder, and keep the ports folder on a local disk.",
        ),
        9 => env(
            "the game was killed (SIGKILL)",
            "Something outside the port ended it at once, most often the kernel's out-of-memory killer when RAM and swap ran out.",
            "Close other programs, add swap, or pick a port profile that uses less memory. `journalctl -k | grep -i oom` shows whether memory ran out.",
        ),
        1 | 2 | 15 => env(
            "the game was stopped from outside",
            "The process received a request to quit from the system or another program.",
            "Launch it again; if it keeps happening, check what else is closing it.",
        ),
        _ => port(
            format!("the game was stopped by signal {signal}"),
            "The process ended on a signal rather than exiting by itself.",
            "Try a newer build of the port.",
        ),
    }
}

fn unknown_failure(exit_code: i32, text: &str) -> FailureInfo {
    if contains_ci(text, "panicked at") {
        return port(
            "the port panicked",
            "The port's own code hit a panic and stopped itself. Panics are bugs in the port.",
            "Try a newer build of the port.",
        );
    }
    let code = exit_code as u32;
    if code > 0 && code <= 0xFFFF {
        return port(
            format!("the game stopped itself with code {code}"),
            "The process ended on its own with a normal exit code; the launcher did not stop it. Ports use this for missing files, bad settings or an unhandled error.",
            "Open the port's log in its folder and read the first error, then try another build.",
        );
    }
    if code >= 0x8000_0000 {
        return port(
            format!("the game was stopped by Windows (0x{code:08X})"),
            "Windows ended the game process with an exception status. The launcher only starts the process and reads its output, so the fault is inside the port or a library it loads.",
            "Read the first error line in the port's log, then try a newer build of the port.",
        );
    }
    FailureInfo {
        kind: FailureKind::Unknown,
        reason: format!("exit code {exit_code} (0x{code:08X})"),
        explanation: "The launcher does not recognise this exit code, so it may be its own fault."
            .to_owned(),
        advice: "A report with the log below is the fastest way to find out.".to_owned(),
        needs_vc_runtime: false,
    }
}

/// Reads a process exit code the way the WPF FailureClassifier does.
pub fn classify(exit_code: i32, output: &str) -> FailureInfo {
    let code = exit_code as u32;
    let text = strip(output);
    if contains_ci(&text, "cannot run the translated shaders") {
        return env(
            "this Direct3D 12 cannot run the translated shaders",
            "The port needs Shader Model 6.6 with directly indexed descriptor heaps. Windows 10's own Direct3D 12 does not provide it (Windows 11 does, or Windows 10 with the Agility SDK beside the executable). Under Proton it depends on the vkd3d-proton build the Proton version carries.",
            "On Windows, use Windows 11 or keep the port's D3D12\\D3D12Core.dll beside its exe. On Linux, try Proton Experimental or a newer Proton; Whiplash also asks for a high-end AMD card and 64 GB of RAM, and an integrated GPU is below it.",
        );
    }
    if contains_ci(&text, "os error 4551")
        || contains_ci(&text, "Application Control policy has blocked")
    {
        return env(
            "Windows blocked the build scripts the port uses",
            "Windows Application Control refused to run the small programs cargo builds for its dependencies (\"An Application Control policy has blocked this file\", os error 4551). This is Windows Smart App Control, or a WDAC policy from work or school, and it is not a problem with the port.",
            "On a personal PC, turn off Smart App Control: Windows Security > App & browser control > Smart App Control > Off, then press Retry install. On a managed PC the WDAC policy is set by IT.",
        );
    }
    if contains_ci(&text, "Repository unavailable due to DMCA")
        || (contains_ci(&text, "DMCA") && contains_ci(&text, "takedown"))
    {
        return env(
            "GitHub took this port's repository down (DMCA)",
            "GitHub answered the clone with a 403 and a takedown notice: the repository no longer exists for anyone. Nothing on this PC is at fault, and retrying the same address cannot work.",
            "The launcher looked for a copy and found none, or copies are switched off in Settings, Updates. Open Tools and use Change repository link to point it at a copy, or wait for the port to be updated.",
        );
    }
    // PengVIn ends itself before Linux would.
    if ["about to run out of RAM", "about to run out of memory"]
        .iter()
        .any(|sign| contains_ci(&text, sign))
    {
        return env(
            "the port ran out of memory",
            "The port closed itself because the PC had almost no memory left. Graphics that are part of the processor take theirs from the same memory, so 16 GB is very tight.",
            "Close the browser and other programs first. Then set the Xbox console profile to Series S, turn ray tracing off and pick a lower output resolution in the port's options. More swap space helps too.",
        );
    }
    if code != 0 && contains_ci(&text, "memory allocation of") && contains_ci(&text, "bytes failed")
    {
        let amount = regex::Regex::new(r"memory allocation of (\d+) bytes failed")
            .ok()
            .and_then(|re| re.captures(&text))
            .and_then(|caps| caps.get(1))
            .and_then(|m| m.as_str().parse::<u64>().ok())
            .map(|bytes| format!("{} MB", bytes / 1024 / 1024))
            .unwrap_or_else(|| "a block".to_owned());
        return port(
            "the port ran out of memory",
            format!(
                "The port's allocator asked for {amount} and Windows had no commit left to give it, so the runtime aborted. These ports map tens of gigabytes of title memory, and on a machine whose graphics share the system RAM, or one with little free commit, a small request is what fails first."
            ),
            "Close browsers, overlays and other games, keep the Windows page file system-managed (and large), and lower the in-game resolution and settings. On 16 GB or an integrated GPU, another port with a smaller memory footprint is the realistic answer.",
        );
    }
    if code != 0 && (contains_ci(&text, "panicked at") || contains_ci(&text, "RUST_BACKTRACE=1")) {
        return port(
            "the port panicked and aborted",
            "The port's own Rust code hit a panic - an unexpected value, a failed check, or memory it could not allocate - and aborted the process. Windows records an abort as 0xC0000409 (\"fail fast\"), which is why the exit code looks like a security error. It is a bug in the port.",
            "Try a newer build of the port. The line just above the RUST_BACKTRACE note names the panic, and that port's own issue tracker is the right place to send it.",
        );
    }
    if contains_ci(&text, "requires Direct3D 12 enhanced barriers")
        || contains_ci(&text, "no D3D12 enhanced barriers")
    {
        return env(
            "this graphics card or its driver is too old for the port",
            "The port needs a part of DirectX 12 called enhanced barriers, and the graphics driver on this PC does not have it. Older cards such as the RX 400 and RX 500 series often lack it.",
            "Install the newest graphics driver first. If it says the same after that, this card cannot run the port, so try another one from the list.",
        );
    }
    if contains_ci(&text, "of the game's archives are not beside") {
        let mut listed = text.as_str();
        if let Some(colon) = listed.to_ascii_lowercase().find("not beside")
            && let Some(rest) = listed[colon..].find(':')
        {
            listed = listed[colon + rest + 1..]
                .split('\n')
                .next()
                .unwrap_or("")
                .trim();
        }
        let listed = if listed == text { "" } else { listed };
        return port(
            "the port cannot find the game's archives in its folder",
            format!(
                "Before starting, the port checks that the game's archives sit beside the title exe and stopped because {} are missing. The launcher links your game folder into the port when it installs, so this means the game folder did not have them then, or the port's folder is out of date. Antivirus often quarantines parts of a repack, which looks exactly like this.",
                if listed.is_empty() {
                    "some of them"
                } else {
                    listed
                }
            ),
            "Check your game folder for those files (Windows Security > Protection history shows quarantined items), then open the port's page and press Tools, Repair game files, so they are linked in. If they are missing from the game folder too, re-extract them from your download.",
        );
    }
    if code != 0
        && [
            "0x887A0005",
            "0x887A0006",
            "GPU device removed",
            "graphics driver lost the card",
        ]
        .iter()
        .any(|sign| contains_ci(&text, sign))
    {
        let advice = if contains_ci(&text, "larp") && contains_ci(&text, "RADV") {
            "In the port's options, turn on \"Radeon crash fix (Linux)\". If it started after an update, also set \"New speed options\" to off. On integrated graphics, use the Series S profile, 1280x720 and lower texture detail."
        } else if contains_ci(&text, "larp_gpu::reflex") {
            // Only NVIDIA cards write Reflex lines. Numbers: the port's own reports for 1.1.2.
            "Set \"Frame generation\" to Off or 2x in the port's options. The makers of Vodka Continued see this crash most with 3x and 4x, and on Windows least with driver 617.42. If it stays, lower the resolution and texture detail."
        } else if contains_ci(&text, "larp") {
            "If it started after an update, set \"New speed options\" to off in the port's options. Otherwise lower the resolution and texture detail, and update the graphics driver."
        } else {
            "Lower the resolution and texture detail, turn off overclocks, and update the graphics driver. If it started after an update of the port, go back to the version before it."
        };
        return port(
            "the graphics card stopped responding",
            "The graphics driver reset the card while the port was using it. That happens when a frame takes too long, video memory runs out, or the port sends the card something its driver cannot handle.",
            advice,
        );
    }
    // Where the game gives up on appdata0.rpf, the first of its files that it opens.
    if ["dll+0x2237178", "dll+0x2237320"].iter().any(|place| {
        contains_ci(
            &text,
            &format!("0x80000003 at larp-image-b99f876b74d4a77f.{place}"),
        )
    }) {
        return port(
            "the game could not open appdata0.rpf",
            "The game stops at this place when appdata0.rpf is missing or damaged. It has to be in the same folder as game_scarlett_master.exe.",
            "Check that appdata0.rpf is in your game folder, then open the port's page and press Tools, Repair game files. If it is there and this happens again, extract that file from your download once more.",
        );
    }
    if code != 0 {
        let mut module = find_module_frame(&text).unwrap_or_default();
        let dump = find_quoted_dump(&text);
        let crash_log = find_crash_log(&text);
        if module.to_ascii_lowercase().starts_with("kernel32")
            || module.to_ascii_lowercase().starts_with("ntdll")
            || module.to_ascii_lowercase().starts_with("kernelbase")
            || module.to_ascii_lowercase().starts_with("ucrtbase")
        {
            module.clear();
        }
        if !module.is_empty() || dump.is_some() || crash_log.is_some() {
            let what = if !module.is_empty() {
                format!("The port faulted inside {module}")
            } else {
                "The port faulted and its handler wrote a crash report".to_owned()
            };
            let dump_note = dump
                .as_ref()
                .map(|path| format!(" Its crash handler saved a minidump at {path}; that file carries the faulting thread."))
                .unwrap_or_default();
            let log_note = crash_log
                .as_ref()
                .map(|path| format!(" It also wrote a crash log at {path}."))
                .unwrap_or_default();
            let attach = match (dump.is_some(), crash_log.is_some()) {
                (true, true) => {
                    "Attach that .dmp and that crash log to the port's own issue tracker. "
                }
                (true, false) => "Attach that .dmp to the port's own issue tracker. ",
                (false, true) => "Attach that crash log to the port's own issue tracker. ",
                (false, false) => "",
            };
            let reason = if !module.is_empty() {
                format!("the port crashed inside {module}")
            } else if dump.is_some() {
                "the port crashed and wrote a dump".to_owned()
            } else {
                "the port crashed and wrote a report".to_owned()
            };
            return port(
                reason,
                format!(
                    "{what}, then the process ended with {}.{dump_note}{log_note} The Backtrace upload in the log is that same handler trying to send the report and failing; a blocked upload is a consequence of the crash, not its cause, and nothing the launcher does runs inside that code.",
                    status_text(code)
                ),
                format!(
                    "{attach}Try a newer build of the port first. Lowering the resolution and the settings that lean on video memory is worth a try on a card with little of it."
                ),
            );
        }
    }
    if code != 0
        && (contains_ci(&text, "BacktraceBreakpad")
            || contains_ci(&text, "Crashpad")
            || contains_ci(&text, "Breakpad")
            || contains_ci(&text, "minidump written"))
    {
        return port(
            "the port crashed inside its own runtime",
            "The port's own crash reporter (Backtrace/Breakpad, built into the runtime) wrote its report, then Windows ended the process with an exception status. The crash is inside the port.",
            "Look for the crash report in the port's folder, try a newer build, and send it to that port's own tracker.",
        );
    }
    if code == 0x8000_0003 || code == 0x8000_0004 {
        return port(
            "the game hit a debug break and stopped",
            "The port called a debug break - an assertion, a guard in its own code, or its crash handler deciding it could not continue. Windows reports that as 0x80000003. Nothing outside the port asked for it.",
            "Try a newer build of the port. The line just before the break in the log names what failed; the port's own tracker is the right place for it.",
        );
    }
    #[cfg(unix)]
    if let Some(signal) = match exit_code {
        -64..=-2 => Some(-exit_code),
        // The shell's own spelling of "ended by signal N".
        129..=192 => Some(exit_code - 128),
        _ => None,
    } {
        return signal_failure(signal);
    }
    match code {
        0xC000_0005 => port(
            "the game crashed with an access violation",
            "The port read or wrote memory it does not own. This happens inside the game: a missing shader, a renderer path, or running out of video memory. The launcher only starts the process and reads its output, so it cannot prevent or catch this.",
            "Look for a newer build of the port, and try a different port if it happens again.",
        ),
        0xC000_001D => port(
            "the game used a CPU instruction this PC cannot run",
            "The port was built for a newer instruction set than this processor provides.",
            "Use another build of the port; nothing on the launcher side can change this.",
        ),
        0xC000_0094 => port(
            "the game divided by zero",
            "A calculation inside the port failed. That is a bug in the port.",
            "Try a newer build of the port.",
        ),
        0xC000_00FD => port(
            "the game ran out of stack",
            "The port recursed until Windows stopped it. That is a bug in the port.",
            "Try a newer build of the port.",
        ),
        0xC000_0096 => port(
            "the game tried an instruction Windows does not allow here",
            "The port executed a privileged instruction, which a normal user process cannot do.",
            "Try a newer build of the port.",
        ),
        0xC000_0602 => port(
            "the game failed fast",
            "The port's runtime decided it could not continue and asked Windows to end it immediately.",
            "Try a newer build of the port; its log has the line that stopped it.",
        ),
        0xC000_0017 => env(
            "the port ran out of memory",
            "Windows could not give the port any more memory. Close what is running and try again.",
            "Close other games and browsers, check the page file is system-managed, then launch again.",
        ),
        0xC000_0139 => env(
            "a DLL the port needs is the wrong version",
            "A library the port loads was found but does not export what the port expects, usually a mismatched Visual C++ runtime or an old copy beside the exe.",
            "Install the Visual C++ x64 redistributable and remove stray DLLs from the port folder.",
        ),
        0xC000_0374 => port(
            "the game corrupted its own heap",
            "The port damaged its memory bookkeeping and Windows terminated it.",
            "Try a newer build of the port; this is not something the launcher causes.",
        ),
        0xC000_0409 => port(
            "the game aborted itself",
            "Windows stopped the port with a fail-fast abort - the same exit code a Rust panic produces. Something inside the port decided it could not continue.",
            "Try a newer build of the port; its log has the line that stopped it.",
        ),
        3011 => port(
            "Coroq closed so it can start again",
            "A setting you changed in its menu only takes effect after a restart.",
            "Press Play again.",
        ),
        1_313_817_424 => env(
            "this processor is too old for the port",
            "Coroq needs a processor with AVX2, and this one does not have it.",
            "Pick another port for this PC.",
        ),
        0xC000_041D => port(
            "the game threw an exception in a callback and was stopped",
            "The port reported a fatal error to Windows itself.",
            "Try a newer build of the port.",
        ),
        0xC000_007B => port(
            "the game binary has the wrong architecture",
            "The port is a 32-bit or otherwise incompatible binary for this system.",
            "Use another build of the port.",
        ),
        0xC000_0135 => FailureInfo {
            kind: FailureKind::Environment,
            reason: "a DLL the port needs is missing".to_owned(),
            explanation: "Windows could not find a library the port links against, usually the Microsoft Visual C++ x64 runtime.".to_owned(),
            advice: "Install the Visual C++ x64 redistributable from aka.ms/vs/17/release/vc_redist.x64.exe, then launch again.".to_owned(),
            needs_vc_runtime: true,
        },
        0xC000_0142 => FailureInfo {
            kind: FailureKind::Environment,
            reason: "a DLL failed to start".to_owned(),
            explanation: "A library the port loads could not initialise.".to_owned(),
            advice: "Install the Visual C++ x64 redistributable and reboot if it repeats.".to_owned(),
            needs_vc_runtime: true,
        },
        0xC000_0006 => env(
            "a file could not be read from disk",
            "Windows hit an I/O error while the game was reading its files.",
            "Check the drive for errors and verify the game folder.",
        ),
        0xFFFF_FFFF => env(
            "the port stopped with -1",
            "The port reported a failure of its own.",
            "Check the port's log in its folder for the first error line.",
        ),
        _ if contains_ci(&text, "Xalia") && contains_ci(&text, "Win32 exception ignored") => env(
            "the port stopped, and its log ends in a harmless Wine-Mono warning",
            "The last lines are Xalia, the accessibility layer inside Wine-Mono, saying it ignored a Win32 exception. It is noise: Xalia logs it whenever a window it watches closes. The run stopped for a reason earlier in the log.",
            "Scroll up in the log to the first error or the last line before the Xalia warning; that is the cause. If nothing else looks wrong, run the port again with the log open.",
        ),
        _ => unknown_failure(exit_code, &text),
    }
}

/// Whether an install failed because a server was busy, blocked or not there at all. The system
/// words such errors in its own language, so its error number counts.
pub(crate) fn out_of_reach(text: &str) -> bool {
    text.contains(crate::install::NO_ANSWER)
        || [
            "connection failed",
            "dns failed",
            "timed out",
            "download connection failed",
        ]
        .iter()
        .any(|sign| contains_ci(text, sign))
        || regex::Regex::new(
            r"HTTP 5\d\d|\(os error (?:10050|10051|10053|10054|10060|10061|10065|1100[1-4]|101|104|110|111|113)\)",
        )
        .is_ok_and(|sign| sign.is_match(text))
}

/// The first web address in a text, without what comes after its name.
fn host_in(text: &str) -> Option<&str> {
    let rest = text.split_once("://")?.1;
    rest.split(['/', ':', ' ', '\'', '"', '?'])
        .next()
        .filter(|host| host.contains('.'))
}

/// Classifies an install error the way the WPF installer dialog does.
pub fn classify_install(message: &str) -> FailureInfo {
    let text = strip(message);
    // First, because a threat can have any name.
    if text.contains(crate::virus::STOPPED) {
        return port(
            "the virus check found something in the download",
            format!("{}.", text.trim().trim_end_matches('.')),
            "Look at the port's page to see if others report the same. Only its author can say what the file does.",
        );
    }
    if contains_ci(&text, "Repository unavailable due to DMCA")
        || (contains_ci(&text, "DMCA") && contains_ci(&text, "takedown"))
    {
        return env(
            "GitHub took this port's repository down (DMCA)",
            "GitHub answered the clone with a 403 and a takedown notice: the repository no longer exists for anyone. Nothing on this PC is at fault, and retrying the same address cannot work.",
            "The launcher looked for a copy and found none, or copies are switched off in Settings, Updates. Open Tools and use Change repository link to point it at a copy, or wait for the port to be updated.",
        );
    }
    // Found and first fixed by timorjay in pull request 350.
    if regex::Regex::new(
        r"(?i)\b(?:HTTP(?: Error|/[0-9.]+)?\s+|success:\s*|returned error:\s*)451(?:\s|[:.,)]|$)",
    )
    .is_ok_and(|status| status.is_match(&text))
    {
        return env(
            "the download is blocked for legal reasons (HTTP 451)",
            "The site that hosts this port reported a legal restriction, so the file cannot be fetched from there. Nothing on this PC is at fault, and retrying the same address will not help.",
            "The launcher looked for a copy and found none, or copies are switched off in Settings, Updates. Open Tools and use Change repository link to point it at a copy, or wait for the port to be updated.",
        );
    }
    if contains_ci(&text, "rate limit") || text.contains("403") {
        let advice = if crate::net::github_token_configured() {
            "The saved GitHub token's 5,000 requests an hour are used up too. Wait until the limit resets, or save another token in Settings, Advanced, then press Retry install."
        } else {
            "Wait until the limit resets - usually within an hour - then press Retry install. A GitHub token in Settings, Advanced raises the limit to 5,000 requests an hour."
        };
        return env(
            "GitHub's hourly limit was reached",
            "GitHub allows a limited number of requests per hour from one connection. The install stopped before anything was placed.",
            advice,
        );
    }
    if contains_ci(&text, "SSL")
        || contains_ci(&text, "TLS")
        || contains_ci(&text, "handshake")
        || contains_ci(&text, "certificate")
    {
        return env(
            "the secure connection to GitHub was interrupted",
            "Something between this PC and GitHub ended or rewrote the TLS handshake: an antivirus that inspects HTTPS, a corporate proxy, or a VPN.",
            "Allow github.com in that tool, or turn off HTTPS scanning for it, then press Retry install.",
        );
    }
    if contains_ci(&text, "checksum")
        || contains_ci(&text, "SHA-256")
        || contains_ci(&text, "did not match")
    {
        return env(
            "the download did not match its published checksum",
            "The file arrived but was not the file GitHub published for it, so it was deleted before anything was unpacked. A proxy or a cache that rewrites downloads does this.",
            "Press Retry install. If it happens twice, allow github.com in your antivirus or proxy first.",
        );
    }
    if contains_ci(&text, "no space")
        || contains_ci(&text, "not enough space")
        || contains_ci(&text, "0x80070070")
        // Windows and Linux in any language.
        || contains_ci(&text, "(os error 112)")
        || contains_ci(&text, "(os error 28)")
        || contains_ci(&text, "disk full")
    {
        return env(
            "the drive ran out of space",
            "A source build needs about 15 GB free before it links, and the ports folder has less.",
            "Free space on the drive that holds the ports folder, or move the ports folder in Settings.",
        );
    }
    if contains_ci(&text, "too long")
        || (contains_ci(&text, "path") && contains_ci(&text, "length"))
    {
        return env(
            "a file path is too long for this folder",
            "The port's folder nested deeper than Windows can address. Long paths are enabled in the launcher's own manifest, but a port that copies its own tree can still exceed the limit.",
            "Move the ports folder closer to the drive root (for example D:\\Ports) and press Retry install.",
        );
    }
    if contains_ci(&text, "corrupt")
        || text.contains("CRC")
        || contains_ci(&text, "unexpected end of archive")
    {
        return env(
            "the downloaded archive was damaged",
            "The archive unpacked only partly, so the install stopped before placing it.",
            "Press Retry install; the launcher deletes the bad archive first.",
        );
    }
    if text.contains("404")
        || contains_ci(&text, "taken down")
        || contains_ci(&text, "no downloadable files")
    {
        return port(
            "the project or its release is gone",
            "The repository or its latest release no longer exists. Projects in this scene are removed regularly.",
            "Look for another build of the same project, or another port on the board.",
        );
    }
    if out_of_reach(&text) {
        let host = host_in(&text).unwrap_or("the download server");
        return env(
            format!("{host} could not be reached"),
            "The server did not answer or the connection was cut off before the files arrived. It can be busy for a while, and some internet providers and countries block sites like this one.",
            "Try again in a few minutes. If it keeps failing, use a VPN, or enter a proxy in Settings, then press Retry install.",
        );
    }
    if contains_ci(&text, "network")
        || contains_ci(&text, "timed out")
        || contains_ci(&text, "connection")
        || contains_ci(&text, "sending the request")
        || contains_ci(&text, "underlying connection")
        || contains_ci(&text, "ssl")
        || contains_ci(&text, "name or service")
        || contains_ci(&text, "no such host")
    {
        return env(
            "the download could not reach GitHub",
            "The connection failed or was blocked before any file arrived.",
            "Check the network, a proxy or a firewall, then press Retry install.",
        );
    }
    if contains_ci(&text, "automatically")
        && (contains_ci(&text, "git") || contains_ci(&text, "rust"))
    {
        return env(
            "a build tool could not be installed",
            "The launcher installs git and Rust itself, and that step failed.",
            "Install the named tool once by hand, then press Retry install.",
        );
    }
    if contains_ci(&text, "denied") || contains_ci(&text, "disk") || contains_ci(&text, "space") {
        return env(
            "a file or folder could not be written",
            "The drive refused a write: permissions, free space or a file in use.",
            "Check free space and that the ports folder is writable, then retry.",
        );
    }
    FailureInfo {
        kind: FailureKind::Unknown,
        reason: "the install failed unexpectedly".to_owned(),
        explanation: "The launcher does not recognise this error, so a report with the log may be the fastest way to find out.".to_owned(),
        advice: "A prefilled report is ready.".to_owned(),
        needs_vc_runtime: false,
    }
}

// ------------------------------------------------------------------------------------ history

/// Remembers recent failures so a repeat one says so instead of looking new.
pub fn history_note(local_root: &Path, exit_code: i32, output: &str) -> Option<String> {
    let cleaned = strip(output);
    let line = cleaned
        .split('\n')
        .rev()
        .map(|line| line.trim())
        .find(|line| !line.is_empty())
        .unwrap_or("");
    let short: String = line.chars().take(80).collect();
    let signature = format!("{exit_code}|{short}");
    let path = local_root.join("failures.json");
    let mut list: Vec<(String, i64)> = fs::read_to_string(&path)
        .ok()
        .and_then(|raw| {
            serde_json::from_str::<serde_json::Value>(raw.trim_start_matches('\u{feff}')).ok()
        })
        .and_then(|value| value.as_array().cloned())
        .map(|items| {
            items
                .into_iter()
                .filter_map(|item| {
                    let signature = item.get("Signature").and_then(|v| v.as_str())?.to_owned();
                    let at = item
                        .get("At")
                        .and_then(|v| v.as_str())
                        .and_then(parse_iso_seconds)
                        .unwrap_or(0);
                    Some((signature, at))
                })
                .collect()
        })
        .unwrap_or_default();
    let now = crate::store::now_unix();
    let previous = list
        .iter()
        .filter(|(sig, _)| *sig == signature)
        .map(|(_, at)| *at)
        .max();
    list.retain(|(_, at)| now - *at <= 7 * 86_400);
    list.push((signature, now));
    let serialized: Vec<serde_json::Value> = list
        .iter()
        .map(|(signature, at)| serde_json::json!({"Signature": signature, "At": iso_utc(*at)}))
        .collect();
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let _ = fs::write(
        &path,
        serde_json::to_string(&serialized).unwrap_or_else(|_| "[]".to_owned()),
    );
    let previous = previous?;
    let minutes = (now - previous) / 60;
    let ago = match minutes {
        ..90 => vl_core::count_text(minutes.max(1), "minute"),
        90..2880 => vl_core::count_text(minutes / 60, "hour"),
        _ => vl_core::count_text(minutes / 1440, "day"),
    };
    Some(format!("The same failure happened {ago} ago."))
}

fn parse_iso_seconds(raw: &str) -> Option<i64> {
    let raw = raw.trim();
    if raw.len() < 19 {
        return None;
    }
    let year: i64 = raw.get(0..4)?.parse().ok()?;
    let month: i64 = raw.get(5..7)?.parse().ok()?;
    let day: i64 = raw.get(8..10)?.parse().ok()?;
    let hour: i64 = raw.get(11..13)?.parse().ok()?;
    let minute: i64 = raw.get(14..16)?.parse().ok()?;
    let second: i64 = raw.get(17..19)?.parse().ok()?;
    let y = year - if month <= 2 { 1 } else { 0 };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = month + if month > 2 { -3 } else { 9 };
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    Some(days * 86_400 + hour * 3600 + minute * 60 + second)
}

fn iso_utc(seconds: i64) -> String {
    let days = seconds.div_euclid(86_400);
    let rem = seconds.rem_euclid(86_400);
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = mp + if mp < 10 { 3 } else { -9 };
    let year = year + if month <= 2 { 1 } else { 0 };
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
        rem / 3600,
        (rem % 3600) / 60,
        rem % 60
    )
}

// ------------------------------------------------------------------------------------ reports

/// Replaces a path in every spelling a log may use: as it is, escaped as in JSON, and with
/// forward slashes.
fn hide_path(text: &str, path: &str, placeholder: &str) -> String {
    let mut out = ci_replace(text, path, placeholder);
    if path.contains('\\') {
        out = ci_replace(&out, &path.replace('\\', "\\\\"), placeholder);
        out = ci_replace(&out, &path.replace('\\', "/"), placeholder);
    }
    out
}

fn ci_replace(text: &str, value: &str, placeholder: &str) -> String {
    if value.trim().is_empty() {
        return text.to_owned();
    }
    // ASCII-only folding keeps byte offsets identical to `text`, so slicing stays on char boundaries.
    let lower = text.to_ascii_lowercase();
    let needle = value.to_ascii_lowercase();
    let mut out = String::with_capacity(text.len());
    let mut index = 0;
    while let Some(pos) = lower[index..].find(&needle) {
        let start = index + pos;
        out.push_str(&text[index..start]);
        out.push_str(placeholder);
        index = start + value.len();
    }
    out.push_str(&text[index..]);
    out
}

/// Replaces local paths and user names with placeholders before a report leaves this PC.
pub fn sanitize(
    text: &str,
    port_id: Option<&str>,
    settings: &Settings,
    local_root: &Path,
) -> String {
    if text.is_empty() {
        return String::new();
    }
    let mut result = text.to_owned();
    if let Some(port_id) = port_id {
        let port_dir = crate::store::port_dir(local_root, settings, port_id);
        result = hide_path(&result, &port_dir.to_string_lossy(), "<port folder>");
    }
    let workspace = crate::ports::workspace_path(local_root, settings);
    result = hide_path(&result, &workspace.to_string_lossy(), "<ports folder>");
    if let Some(game) = settings.game_folder() {
        result = hide_path(&result, game, "<game folder>");
    }
    result = hide_path(
        &result,
        &local_root.to_string_lossy(),
        "%LOCALAPPDATA%\\ViceLauncher",
    );
    if let Ok(profile) = std::env::var("USERPROFILE").or_else(|_| std::env::var("HOME")) {
        result = hide_path(&result, &profile, "%USERPROFILE%");
    }
    result
}

fn machine_line(rig: &Rig) -> String {
    let os = crate::board::os_name();
    format!(
        "{} · {} ({} GB) · {} · {} GB RAM",
        if os == "windows" { "Windows" } else { "Linux" },
        if rig.gpu_name.trim().is_empty() {
            "Unknown GPU"
        } else {
            rig.gpu_name.trim()
        },
        rig.vram_gb,
        crate::board::cpu_name(),
        rig.ram_gb
    )
}

pub fn issue_title(stage: &str, port_name: &str) -> String {
    format!("{stage}: {port_name}")
}

#[allow(clippy::too_many_arguments)]
pub fn issue_body(
    stage: &str,
    port_id: &str,
    port_name: &str,
    repo: &str,
    error: &str,
    log_tail: &str,
    settings: &Settings,
    rig: &Rig,
    local_root: &Path,
) -> String {
    let mut out = String::new();
    out.push_str("**What happened**\n");
    out.push_str(&format!("{stage} for **{port_name}** (`{repo}`).\n\n"));
    out.push_str("**Error**\n```\n");
    out.push_str(sanitize(error, Some(port_id), settings, local_root).trim());
    out.push_str("\n```\n\n**App**\n");
    out.push_str(&format!("- ViceLauncher {}\n", env!("CARGO_PKG_VERSION")));
    out.push_str(&format!("- {}\n\n", machine_line(rig)));
    if !log_tail.trim().is_empty() {
        out.push_str("**Log (last lines)**\n```\n");
        out.push_str(sanitize(log_tail, Some(port_id), settings, local_root).trim_end());
        out.push_str("\n```\n\n");
    }
    out.push_str("_Paths were replaced with placeholders before this page opened. Remove anything else you do not want public, then submit._\n");
    out
}

fn url_encode(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for byte in text.as_bytes() {
        match *byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(*byte as char)
            }
            b' ' => out.push_str("%20"),
            other => out.push_str(&format!("%{other:02X}")),
        }
    }
    out
}

/// Keeps a report short enough for a link. The log loses its first lines, not its last: what went
/// wrong is at the end.
fn shorten(body: &str, max: usize) -> String {
    let length = body.chars().count();
    if length <= max {
        return body.to_owned();
    }
    const LOG: &str = "**Log (last lines)**\n```\n";
    if let Some(at) = body.find(LOG) {
        let (head, log) = body.split_at(at + LOG.len());
        if let Some(room) = max.checked_sub(head.chars().count()) {
            let skip = log.chars().count().saturating_sub(room);
            let end: String = log.chars().skip(skip).collect();
            return format!("{head}…{end}");
        }
    }
    let mut short: String = body.chars().take(max).collect();
    short.push_str("\n…(truncated)");
    short
}

pub fn issue_url(title: &str, body: &str) -> String {
    let trimmed = shorten(body, 2200);
    format!(
        "https://github.com/{ISSUE_REPO}/issues/new?title={}&body={}&labels=bug",
        url_encode(title),
        url_encode(&trimmed)
    )
}

pub fn open_issue(title: &str, body: &str) -> Result<(), String> {
    vl_platform::open_url(&issue_url(title, body))
}

#[allow(clippy::too_many_arguments)]
pub fn port_crash_url(
    port_id: &str,
    port_name: &str,
    exit_code: i32,
    log: &str,
    settings: &Settings,
    rig: &Rig,
    local_root: &Path,
) -> String {
    let tail = crash_lines(
        &sanitize(&strip(log), Some(port_id), settings, local_root),
        3000,
    );
    let system = sanitize(&machine_line(rig), Some(port_id), settings, local_root);
    let code = format!("{exit_code} (0x{:08X})", exit_code as u32);
    format!(
        "https://github.com/{ISSUE_REPO}/issues/new?template=port-crash.yml&port={}&code={}&log={}&system={}",
        url_encode(port_name),
        url_encode(&code),
        url_encode(&tail),
        url_encode(&system)
    )
}

pub fn search_issues_url(body: &str, title: &str) -> String {
    let mut line = body
        .split('\n')
        .map(|line| line.trim())
        .find(|line| !line.is_empty())
        .unwrap_or(title)
        .to_owned();
    if line.chars().count() > 80 {
        line = line.chars().take(80).collect();
    }
    format!(
        "https://github.com/{ISSUE_REPO}/issues?q={}",
        url_encode(&format!("is:issue {line}"))
    )
}

/// Zips the report, the launcher log and the port's logs into the output folder.
pub fn save_diagnostics(
    local_root: &Path,
    settings: &Settings,
    port_id: &str,
    body: &str,
) -> Option<PathBuf> {
    let output_root = settings
        .string("outputFolder")
        .map(str::trim)
        .filter(|folder| !folder.is_empty())
        .map(crate::store::expand_env)
        .map(PathBuf::from)
        .unwrap_or_else(|| local_root.join("output"));
    let dir = output_root.join("diagnostics");
    fs::create_dir_all(&dir).ok()?;
    let stamp = iso_utc(crate::store::now_unix())
        .replace(['-', ':', 'T', 'Z'], "")
        .chars()
        .collect::<String>();
    let zip_path = dir.join(format!("{port_id}-{}.zip", &stamp[..stamp.len().min(15)]));
    let file = fs::File::create(&zip_path).ok()?;
    let mut writer = zip::ZipWriter::new(file);
    let options =
        zip::write::FileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    let add = |writer: &mut zip::ZipWriter<fs::File>, name: &str, text: String| {
        if writer.start_file(name, options).is_ok() {
            let _ = writer.write_all(text.as_bytes());
        }
    };
    add(
        &mut writer,
        "report.txt",
        sanitize(body, Some(port_id), settings, local_root),
    );
    let logs_dir = crate::store::logs_dir(local_root, settings, port_id);
    let mut port_logs: Vec<(std::time::SystemTime, PathBuf)> = fs::read_dir(&logs_dir)
        .ok()
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let modified = entry.metadata().ok()?.modified().ok()?;
            Some((modified, entry.path()))
        })
        .collect();
    port_logs.sort_by_key(|entry| std::cmp::Reverse(entry.0));
    for (_, path) in port_logs.into_iter().take(4) {
        if let Ok(mut file) = fs::File::open(&path) {
            let mut bytes = Vec::new();
            let _ = file.read_to_end(&mut bytes);
            let text = String::from_utf8_lossy(&bytes);
            if let Some(name) = path.file_name().and_then(|name| name.to_str()) {
                add(
                    &mut writer,
                    &format!("port-{name}"),
                    sanitize(&text, Some(port_id), settings, local_root),
                );
            }
        }
    }
    let state = crate::store::port_dir(local_root, settings, port_id).join("state.json");
    if let Ok(text) = fs::read_to_string(state) {
        add(
            &mut writer,
            "state.json",
            sanitize(&text, Some(port_id), settings, local_root),
        );
    }
    writer.finish().ok()?;
    Some(zip_path)
}

/// Collects the last lines for one task out of the launcher's combined log buffer.
pub fn task_log_tail(lines: &[String], task: &str, max_lines: usize) -> String {
    let prefix = format!("[{task}] ");
    let matched: Vec<&str> = lines
        .iter()
        .filter_map(|line| line.strip_prefix(&prefix))
        .collect();
    if matched.is_empty() {
        return String::new();
    }
    let start = matched.len().saturating_sub(max_lines);
    strip(&matched[start..].join("\n"))
}

/// Latest log file in a port's logs folder.
pub fn latest_port_log(local_root: &Path, settings: &Settings, port_id: &str) -> Option<PathBuf> {
    let logs_dir = crate::store::logs_dir(local_root, settings, port_id);
    let mut entries: Vec<(std::time::SystemTime, PathBuf)> = fs::read_dir(&logs_dir)
        .ok()?
        .filter_map(Result::ok)
        .filter(|entry| entry.path().is_file())
        .filter_map(|entry| {
            let modified = entry.metadata().ok()?.modified().ok()?;
            Some((modified, entry.path()))
        })
        .collect();
    entries.sort_by_key(|entry| std::cmp::Reverse(entry.0));
    entries.into_iter().next().map(|(_, path)| path)
}

/// Reads the newest port log's tail when the in-memory buffer has nothing.
pub fn port_log_fallback_tail(
    local_root: &Path,
    settings: &Settings,
    port_id: &str,
    max_lines: usize,
) -> String {
    let Some(path) = latest_port_log(local_root, settings, port_id) else {
        return String::new();
    };
    let Ok(raw) = fs::read(path) else {
        return String::new();
    };
    tail(&String::from_utf8_lossy(&raw), max_lines)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_crash_report_shows_the_first_error() {
        let mut log = "old line\n".repeat(900);
        log.push_str("asset read failed\nlarp: unhandled exception 0xC0000005 at game.dll+0x1\n");
        log.push_str(&"  #1 frame\n".repeat(400));
        log.push_str("larp: unhandled exception 0x80000003 at game.dll+0x2\n");
        for _ in 0..200 {
            log.push_str("title said: BacktraceBreakpad:c:\\http_upload.cc:488:parameter `x`\n");
        }
        let short = crash_lines(&log, 3000);
        assert!(short.len() <= 3000);
        let read = short.find("asset read failed").unwrap();
        let first = short.find("0xC0000005").unwrap();
        assert!(read < first && first < short.find("[...]").unwrap());
        assert!(short.ends_with("0x80000003 at game.dll+0x2"));
        assert!(!short.contains("http_upload"));
        // Without an error in it, the end counts; a short log stays whole.
        assert!(crash_lines(&"a line\n".repeat(900), 100).len() <= 100);
        assert_eq!(crash_lines("one\n\ntwo\n", 100), "one\ntwo");
    }

    #[test]
    fn classifier_matches_known_cases() {
        let info = classify(0xC000_0005u32 as i32, "");
        assert_eq!(info.kind, FailureKind::Port);
        assert!(info.reason.contains("access violation"));

        let info = classify(-1, "\x1b[31mRepository unavailable due to DMCA\x1b[0m");
        assert_eq!(info.kind, FailureKind::Environment);

        let log =
            "larp: unhandled exception 0x80000003 at larp-image-b99f876b74d4a77f.dll+0x2237178";
        assert!(
            classify(0x8000_0003u32 as i32, log)
                .reason
                .contains("appdata0.rpf")
        );

        let old = classify(
            -1,
            "Error: VODKA requires Direct3D 12 enhanced barriers (0x887A0004)",
        );
        assert_eq!(old.kind, FailureKind::Environment);
        assert!(old.reason.contains("too old"), "{}", old.reason);
        let info = classify(0, "");
        assert_eq!(info.kind, FailureKind::Unknown);
    }

    #[test]
    fn a_long_report_keeps_the_end_of_its_log() {
        let body = format!(
            "error\n**Log (last lines)**\n```\n{}the reason\n```\n",
            "noise\n".repeat(900)
        );
        let short = shorten(&body, 2200);
        assert!(short.starts_with("error") && short.contains("the reason"));
        assert!(short.chars().count() <= 2201);
    }

    #[test]
    fn install_classifier_and_issue_url_match() {
        let info = classify_install("rate limit exceeded");
        assert_eq!(info.kind, FailureKind::Environment);
        for blocked in [
            "Response status code does not indicate success: 451 (Unknown).",
            "https://example.org/build.zip: HTTP 451",
        ] {
            let info = classify_install(blocked);
            assert!(info.reason.contains("451"));
            assert!(!info.offer_issue());
        }
        assert!(classify_install("unexpected reply for build-451.zip").offer_issue());
        // Issues 397 and 398.
        for (said, host) in [
            (
                "https://git.gtahub.st/api/v1/repos/a/b/releases?limit=50: Connection Failed: Connect error: \u{41f}\u{43e}\u{43f}\u{44b}\u{442}\u{43a}\u{430} (os error 10060)",
                "git.gtahub.st",
            ),
            (
                "No answer from https://iris.radicle.network/z3.git. git said: error: RPC failed; HTTP 503. git exited with 128.",
                "iris.radicle.network",
            ),
        ] {
            let info = classify_install(said);
            assert!(info.reason.contains(host), "{}", info.reason);
            assert!(!info.offer_issue());
        }
        assert!(!out_of_reach("checksum mismatch in part-10060.zip"));
        let lost = classify(
            5,
            "larp: host GPU failure: host GPU device removed after 2 submissions; device removed: 0x887A0005\nnote: the graphics driver lost the card (RADV, Mesa 26.3.2).",
        );
        assert!(lost.advice.contains("Radeon crash fix (Linux)"));
        let nvidia = classify(
            5,
            "INFO larp_gpu::reflex: Reflex auto\nlarp: host GPU failure: device removed while checking relay fences; device removed: 0x887A0005; no debug layer messages (vkd3d-proton has none)",
        );
        assert!(nvidia.advice.contains("Frame generation"));
        let full = classify(
            4,
            "PengVIn: the computer was about to run out of memory, stopping",
        );
        assert_eq!(full.reason, "the port ran out of memory");
        let info = classify_install("weird new error");
        assert!(info.offer_issue());
        let body = "**What happened**\nInstall failed";
        let url = issue_url("Install failed: vodka", body);
        assert!(url.starts_with("https://github.com/LuckyHead11/ViceLauncher/issues/new?title="));
        assert!(url.contains("labels=bug"));
    }

    #[test]
    fn paths_are_hidden_however_they_are_spelled() {
        for text in [
            "C:\\Users\\kim\\a",
            "\"C:\\\\Users\\\\kim\\\\a\"",
            "c:/users/kim/a",
        ] {
            assert!(!hide_path(text, "C:\\Users\\kim", "<home>").contains("kim"));
        }
    }

    #[test]
    fn strip_tail_and_sanitize_work() {
        assert_eq!(strip("\x1b[31mred\x1b[0m"), "red");
        assert_eq!(tail("a\n\nb\nc", 2), "b\nc");
        let temp = std::env::temp_dir().join("vl-failure-test");
        let settings = Settings::empty();
        let text = format!("in {}\\port\\app", temp.display());
        let clean = sanitize(&text, Some("port"), &settings, &temp);
        assert!(clean.contains("%LOCALAPPDATA%\\ViceLauncher") || clean.contains("<ports folder>"));
    }
}
