//! Operating-system boundary for ViceLauncher.

pub mod clock;
pub mod desktop;
mod locale;
pub mod nvidia;
pub mod secret;

pub use locale::locale;

use std::env;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Os {
    Windows,
    Linux,
    MacOs,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Capabilities {
    pub os: Os,
    pub proton_launch: bool,
    pub steam_shortcuts: bool,
    pub xinput: bool,
    pub appimage_update: bool,
}

#[cfg(target_os = "windows")]
pub const CAPABILITIES: Capabilities = Capabilities {
    os: Os::Windows,
    proton_launch: false,
    steam_shortcuts: false,
    xinput: true,
    appimage_update: false,
};

#[cfg(target_os = "linux")]
pub const CAPABILITIES: Capabilities = Capabilities {
    os: Os::Linux,
    proton_launch: true,
    steam_shortcuts: true,
    xinput: false,
    appimage_update: true,
};

#[cfg(target_os = "macos")]
pub const CAPABILITIES: Capabilities = Capabilities {
    os: Os::MacOs,
    proton_launch: false,
    steam_shortcuts: false,
    xinput: false,
    appimage_update: false,
};

#[cfg(not(any(target_os = "windows", target_os = "linux", target_os = "macos")))]
compile_error!("ViceLauncher targets Windows, Linux and macOS");

pub fn current_os() -> Os {
    CAPABILITIES.os
}

pub fn capabilities() -> Capabilities {
    CAPABILITIES
}

/// First portable candidate with `portable.txt` owns data in `data/`; otherwise XDG/AppData.
pub fn resolve_local_root(portable_candidates: &[PathBuf], default_data_home: &Path) -> PathBuf {
    for candidate in portable_candidates {
        if candidate.join("portable.txt").is_file() {
            return candidate.join("data");
        }
    }
    default_data_home.join("ViceLauncher")
}

#[cfg(target_os = "windows")]
pub fn data_home() -> PathBuf {
    if let Some(local) = env::var_os("LOCALAPPDATA").filter(|value| !value.is_empty()) {
        return PathBuf::from(local);
    }
    if let Some(profile) = env::var_os("USERPROFILE").filter(|value| !value.is_empty()) {
        return PathBuf::from(profile).join("AppData").join("Local");
    }
    env::temp_dir()
}

#[cfg(target_os = "linux")]
pub fn data_home() -> PathBuf {
    if let Some(xdg) = env::var_os("XDG_DATA_HOME").filter(|value| !value.is_empty()) {
        return PathBuf::from(xdg);
    }
    if let Some(home) = env::var_os("HOME").filter(|value| !value.is_empty()) {
        return PathBuf::from(home).join(".local").join("share");
    }
    env::temp_dir()
}

#[cfg(target_os = "macos")]
pub fn data_home() -> PathBuf {
    env::var_os("HOME")
        .filter(|value| !value.is_empty())
        .map_or_else(env::temp_dir, |home| {
            PathBuf::from(home).join("Library/Application Support")
        })
}

/// A command that never opens a console window of its own: the launcher is a GUI program, so on
/// Windows every console child would otherwise flash one up.
pub fn command(program: impl AsRef<OsStr>) -> Command {
    #[allow(unused_mut)]
    let mut command = Command::new(program);
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        if let Some(path) = tool_path() {
            command.env("PATH", path);
        }
    }
    command
}

/// This process's PATH plus the places Git and Rust install to. The launcher keeps the PATH it was
/// started with, so a tool installed from inside it would stay invisible until a restart.
#[cfg(target_os = "windows")]
pub fn tool_path() -> Option<String> {
    let current = env::var_os("PATH").unwrap_or_default();
    let mut dirs: Vec<PathBuf> = env::split_paths(&current).collect();
    let mut extra: Vec<PathBuf> = Vec::new();
    if let Some(home) = env::var_os("USERPROFILE") {
        extra.push(PathBuf::from(home).join(".cargo").join("bin"));
    }
    for key in ["ProgramFiles", "ProgramFiles(x86)"] {
        if let Some(root) = env::var_os(key) {
            extra.push(PathBuf::from(root).join("Git").join("cmd"));
        }
    }
    if let Some(local) = env::var_os("LOCALAPPDATA").map(PathBuf::from) {
        extra.push(local.join("Programs").join("Git").join("cmd"));
        extra.push(local.join("Microsoft").join("WinGet").join("Links"));
    }
    for dir in extra {
        let known = dirs.iter().any(|known| {
            known
                .to_string_lossy()
                .trim_end_matches(['\\', '/'])
                .eq_ignore_ascii_case(&dir.to_string_lossy())
        });
        if !known && dir.is_dir() {
            dirs.push(dir);
        }
    }
    env::join_paths(dirs).ok()?.into_string().ok()
}

/// The desktop's own program for opening a file, folder or link.
#[cfg(target_os = "linux")]
const OPENER: &str = "xdg-open";
#[cfg(target_os = "macos")]
const OPENER: &str = "/usr/bin/open";

/// Starts a program nobody waits for. It is still reaped, so no zombie stays behind.
#[cfg(unix)]
pub(crate) fn spawn_detached(command: &mut Command) -> std::io::Result<()> {
    let mut child = command.spawn()?;
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

/// Opens a file, folder or URL with the desktop's default handler. Never waits for it.
pub fn open_path(path: &Path) -> Result<(), String> {
    if !path.exists() {
        return Err(format!("{} does not exist", path.display()));
    }
    #[cfg(target_os = "windows")]
    {
        std::process::Command::new("explorer.exe")
            .arg(path)
            .spawn()
            .map(|_| ())
            .map_err(|error| format!("could not open {}: {error}", path.display()))
    }
    #[cfg(unix)]
    {
        spawn_detached(Command::new(OPENER).arg(path))
            .map_err(|error| format!("could not open {}: {error}", path.display()))
    }
}

/// Opens an http(s) URL in the default browser.
pub fn open_url(url: &str) -> Result<(), String> {
    let url = url.trim();
    if !url.starts_with("https://") && !url.starts_with("http://") {
        return Err(format!("not a web link: {url}"));
    }
    open_link(url)
}

/// Opens a link that belongs to another program on this PC, such as `steam://`.
pub fn open_app_link(scheme: &str, link: &str) -> Result<(), String> {
    let ours = link
        .strip_prefix(scheme)
        .is_some_and(|rest| rest.starts_with("://"));
    if !ours || !link.bytes().all(|b| b.is_ascii_graphic() && b != b'"') {
        return Err(format!("not a {scheme} link: {link}"));
    }
    open_link(link)
}

fn open_link(url: &str) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        // Windows handles window messages while it opens the link. On the window's own thread
        // that runs the launcher's code in the middle of a click, which ends the program.
        let url = url.to_owned();
        std::thread::Builder::new()
            .name("open-url".to_owned())
            .spawn(move || {
                if let Err(error) = shell_open_url(&url) {
                    eprintln!("{error}");
                }
            })
            .map(|_| ())
            .map_err(|error| format!("could not open the link: {error}"))
    }
    #[cfg(unix)]
    {
        spawn_detached(Command::new(OPENER).arg(url))
            .map_err(|error| format!("could not open {url}: {error}"))
    }
}

/// Opens a URL via the shell's "open" verb without a `cmd.exe` parse step, so `&` and `|`
/// in query strings stay part of the URL instead of becoming shell operators.
#[cfg(target_os = "windows")]
#[allow(unsafe_code)]
fn shell_open_url(url: &str) -> Result<(), String> {
    use windows_sys::Win32::System::Com::{
        COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoInitializeEx, CoUninitialize,
    };
    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(std::iter::once(0)).collect()
    }
    let operation = wide("open");
    let target = wide(url);
    // SAFETY: the operation/target buffers are NUL-terminated UTF-16 kept alive across the
    // call; the remaining ShellExecuteW arguments are optional and null, and the result is
    // only compared as an integer. COM is only released when it was set up here.
    let result = unsafe {
        let com = CoInitializeEx(
            std::ptr::null(),
            (COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) as u32,
        );
        let result = ShellExecuteW(
            std::ptr::null_mut(),
            operation.as_ptr(),
            target.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            SW_SHOWNORMAL,
        );
        if com >= 0 {
            CoUninitialize();
        }
        result
    };
    if result as isize > 32 {
        Ok(())
    } else {
        Err(format!("could not open {url}"))
    }
}

/// Creates a desktop shortcut for an executable, replacing an existing one with the same name.
pub fn create_desktop_shortcut(
    name: &str,
    target: &Path,
    args: &str,
    working_dir: &Path,
) -> Result<PathBuf, String> {
    let desktop = desktop_dir().ok_or_else(|| "could not find the Desktop folder".to_owned())?;
    let safe: String = name
        .chars()
        .map(|c| if r#"\/:*?"<>|"#.contains(c) { '_' } else { c })
        .collect();
    let safe = if safe.trim().is_empty() {
        "ViceLauncher port".to_owned()
    } else {
        safe
    };
    #[cfg(target_os = "windows")]
    {
        let link = desktop.join(format!("{safe}.lnk"));
        let script = "$s=(New-Object -ComObject WScript.Shell).CreateShortcut($env:VL_LINK);\
$s.TargetPath=$env:VL_TARGET;$s.Arguments=$env:VL_ARGS;$s.WorkingDirectory=$env:VL_WORK; $s.Save()";
        let status = command("powershell")
            .args(["-NoProfile", "-NonInteractive", "-Command", script])
            .env("VL_LINK", &link)
            .env("VL_TARGET", target)
            .env("VL_ARGS", args)
            .env("VL_WORK", working_dir)
            .status()
            .map_err(|error| format!("could not run powershell: {error}"))?;
        if status.success() {
            Ok(link)
        } else {
            Err("could not create the shortcut".to_owned())
        }
    }
    #[cfg(target_os = "linux")]
    {
        std::fs::create_dir_all(&desktop)
            .map_err(|error| format!("could not create {}: {error}", desktop.display()))?;
        let file = desktop.join(format!("{safe}.desktop"));
        let body = format!(
            "[Desktop Entry]\nType=Application\nName={safe}\nComment=Play through ViceLauncher\nExec=\"{}\" {args}\nPath={}\nIcon=applications-games\nTerminal=false\nCategories=Game;\n",
            target.display(),
            working_dir.display()
        );
        let tmp = desktop.join(format!("{safe}.desktop.tmp"));
        std::fs::write(&tmp, body)
            .map_err(|error| format!("could not write {}: {error}", file.display()))?;
        // Desktop environments only launch a .desktop file that is executable.
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o755)).map_err(
                |error| format!("could not mark {} executable: {error}", file.display()),
            )?;
        }
        if let Err(error) = std::fs::rename(&tmp, &file) {
            let _ = std::fs::remove_file(&tmp);
            return Err(format!("could not write {}: {error}", file.display()));
        }
        Ok(file)
    }
    #[cfg(target_os = "macos")]
    {
        mac_shortcut(&desktop, &safe, target, args, working_dir)
    }
}

/// Finder starts programs as `.app` folders, so a shortcut is a small one that runs the launcher.
#[cfg(target_os = "macos")]
fn mac_shortcut(
    desktop: &Path,
    name: &str,
    target: &Path,
    args: &str,
    working_dir: &Path,
) -> Result<PathBuf, String> {
    use std::os::unix::fs::PermissionsExt;
    let app = desktop.join(format!("{name}.app"));
    let programs = app.join("Contents/MacOS");
    let failed = |error: std::io::Error| format!("could not write {}: {error}", app.display());
    std::fs::create_dir_all(&programs).map_err(failed)?;
    let quoted = |path: &Path| format!("'{}'", path.to_string_lossy().replace('\'', "'\\''"));
    let script = programs.join("play");
    std::fs::write(
        &script,
        format!(
            "#!/bin/sh\ncd {} 2>/dev/null\nexec {} {args}\n",
            quoted(working_dir),
            quoted(target)
        ),
    )
    .map_err(failed)?;
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).map_err(failed)?;
    let shown = name
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    std::fs::write(
        app.join("Contents/Info.plist"),
        format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleExecutable</key><string>play</string>
<key>CFBundleIdentifier</key><string>io.github.luckyhead11.ViceLauncher.shortcut</string>
<key>CFBundleName</key><string>{shown}</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>LSUIElement</key><true/>
</dict></plist>
"#
        ),
    )
    .map_err(failed)?;
    Ok(app)
}

/// Gives a child process its own process group/session so stopping it also stops its children.
pub fn isolate_process_group(command: &mut std::process::Command) {
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    #[cfg(not(unix))]
    {
        let _ = command;
    }
}

#[cfg(target_os = "windows")]
pub use stop::wait_for as wait_for_process;

/// Stops a process and its children.
pub fn stop_process_tree(pid: u32) -> Result<(), String> {
    stop_processes(&[pid])
}

/// Stops these processes and everything they started, also when one of them has already ended and
/// left children behind. Succeeds once nothing of them runs any more.
pub fn stop_processes(roots: &[u32]) -> Result<(), String> {
    let own = std::process::id();
    let roots: Vec<u32> = roots
        .iter()
        .copied()
        .filter(|pid| *pid > 0 && *pid <= i32::MAX as u32 && *pid != own)
        .collect();
    if roots.is_empty() {
        return Err("there is no process to stop".to_owned());
    }
    stop::processes(&roots, own)
}

/// Every process whose ancestor is one of `known`, given all `(pid, parent)` pairs.
#[cfg(any(test, unix))]
fn descendants(known: &[u32], links: &[(u32, u32)]) -> Vec<u32> {
    let mut found: Vec<u32> = Vec::new();
    let mut queue = known.to_vec();
    while let Some(current) = queue.pop() {
        for &(pid, parent) in links {
            if parent == current && pid != current && !known.contains(&pid) && !found.contains(&pid)
            {
                found.push(pid);
                queue.push(pid);
            }
        }
    }
    found
}

#[cfg(target_os = "windows")]
#[allow(unsafe_code)]
mod stop {
    use std::collections::HashMap;
    use std::time::{Duration, Instant};
    use windows_sys::Win32::Foundation::{
        CloseHandle, ERROR_INVALID_PARAMETER, FILETIME, GetLastError, HANDLE, INVALID_HANDLE_VALUE,
        WAIT_OBJECT_0,
    };
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW,
        TH32CS_SNAPPROCESS,
    };
    use windows_sys::Win32::System::Threading::{
        GetExitCodeProcess, GetProcessTimes, INFINITE, OpenProcess,
        PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE, PROCESS_TERMINATE,
        TerminateProcess, WaitForSingleObject,
    };

    struct Handle(HANDLE);

    impl Drop for Handle {
        fn drop(&mut self) {
            // SAFETY: the handle came from a successful open and is closed once, here.
            unsafe { CloseHandle(self.0) };
        }
    }

    fn open(pid: u32, access: u32) -> Result<Handle, u32> {
        // SAFETY: a plain call; the handle is owned by the returned guard.
        unsafe {
            let handle = OpenProcess(access, 0, pid);
            if handle.is_null() {
                Err(GetLastError())
            } else {
                Ok(Handle(handle))
            }
        }
    }

    /// Whether a process still runs. One that ended can keep its id while someone holds a handle.
    fn alive(pid: u32) -> bool {
        match open(pid, PROCESS_SYNCHRONIZE) {
            // SAFETY: the handle is live for this call.
            Ok(handle) => unsafe { WaitForSingleObject(handle.0, 0) != WAIT_OBJECT_0 },
            Err(code) => code != ERROR_INVALID_PARAMETER,
        }
    }

    fn started(pid: u32) -> Option<u64> {
        let handle = open(pid, PROCESS_QUERY_LIMITED_INFORMATION).ok()?;
        let zero = FILETIME {
            dwLowDateTime: 0,
            dwHighDateTime: 0,
        };
        let (mut made, mut ended, mut kernel, mut user) = (zero, zero, zero, zero);
        // SAFETY: the handle is live and the four out-values are owned by this frame.
        let ok =
            unsafe { GetProcessTimes(handle.0, &mut made, &mut ended, &mut kernel, &mut user) };
        (ok != 0).then(|| u64::from(made.dwHighDateTime) << 32 | u64::from(made.dwLowDateTime))
    }

    /// Waits until a process this one did not start has ended. Its exit code, or `None` when it
    /// cannot be watched.
    pub fn wait_for(pid: u32) -> Option<i32> {
        let handle = open(pid, PROCESS_SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION).ok()?;
        let mut code = 0_u32;
        // SAFETY: the handle is live and the out-value is owned by this frame.
        unsafe {
            WaitForSingleObject(handle.0, INFINITE);
            (GetExitCodeProcess(handle.0, &mut code) != 0).then_some(code as i32)
        }
    }

    fn links() -> Vec<(u32, u32)> {
        let mut out = Vec::new();
        // SAFETY: the snapshot handle is checked and owned by the guard; the entry has its size
        // set, as the calls ask for.
        unsafe {
            let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
            if snapshot == INVALID_HANDLE_VALUE {
                return out;
            }
            let snapshot = Handle(snapshot);
            let mut entry: PROCESSENTRY32W = std::mem::zeroed();
            entry.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
            let mut more = Process32FirstW(snapshot.0, &mut entry);
            while more != 0 {
                out.push((entry.th32ProcessID, entry.th32ParentProcessID));
                more = Process32NextW(snapshot.0, &mut entry);
            }
        }
        out
    }

    /// This program and what started it. Windows keeps naming a parent that has ended, so once its
    /// id is used again, these can look like children of a game.
    fn ourselves(own: u32, links: &[(u32, u32)]) -> Vec<u32> {
        let mut line = vec![own];
        let mut child = own;
        while let Some(&(_, parent)) = links.iter().find(|(pid, _)| *pid == child) {
            // A parent that has ended counts no more, nor does a younger program with its id.
            let real = matches!((started(parent), started(child)), (Some(parent), Some(child)) if parent <= child);
            if line.contains(&parent) || !real {
                break;
            }
            line.push(parent);
            child = parent;
        }
        line
    }

    /// Adds all that these processes started, each with the time it started at.
    fn add_children(
        known: &mut HashMap<u32, Option<u64>>,
        ourselves: &[u32],
        links: &[(u32, u32)],
        started: impl Fn(u32) -> Option<u64>,
    ) {
        loop {
            let before = known.len();
            for (pid, parent) in links {
                let Some(&parent) = known.get(parent) else {
                    continue;
                };
                if known.contains_key(pid) || ourselves.contains(pid) {
                    continue;
                }
                let made = started(*pid);
                // A child cannot be older than its parent: that is a reused id.
                if !matches!((made, parent), (Some(child), Some(parent)) if child < parent) {
                    known.insert(*pid, made);
                }
            }
            if known.len() == before {
                return;
            }
        }
    }

    pub fn processes(roots: &[u32], own: u32) -> Result<(), String> {
        let ourselves = ourselves(own, &links());
        // Ids are reused, so each process is remembered with the time it started at.
        let mut known: HashMap<u32, Option<u64>> = roots
            .iter()
            .filter(|pid| !ourselves.contains(pid))
            .map(|&pid| (pid, if alive(pid) { started(pid) } else { None }))
            .collect();
        let gone: Vec<u32> = roots.iter().copied().filter(|&pid| !alive(pid)).collect();
        let deadline = Instant::now() + Duration::from_secs(4);
        loop {
            add_children(&mut known, &ourselves, &links(), started);
            let left: Vec<u32> = known
                .iter()
                .filter(|(pid, made)| {
                    !gone.contains(pid)
                        && alive(**pid)
                        && (made.is_none() || started(**pid) == **made)
                })
                .map(|(pid, _)| *pid)
                .collect();
            if left.is_empty() {
                return Ok(());
            }
            let mut refused = false;
            for &pid in &left {
                match open(pid, PROCESS_TERMINATE | PROCESS_SYNCHRONIZE) {
                    // SAFETY: the handle is live and was opened with the rights both calls need.
                    Ok(handle) => unsafe {
                        TerminateProcess(handle.0, 1);
                        WaitForSingleObject(handle.0, 300);
                    },
                    Err(_) => refused |= alive(pid),
                }
            }
            if Instant::now() >= deadline {
                return Err(if refused {
                    "Windows did not allow it, because the game runs as administrator. Close it in Task Manager, or start ViceLauncher as administrator."
                } else {
                    "The game was told to close, but Windows is still waiting for it. This happens when the graphics driver hangs. Give it a moment and try again."
                }
                .to_owned());
            }
            std::thread::sleep(Duration::from_millis(40));
        }
    }

    /// A game had id 10, which was the id of a program that started the desktop (20) before.
    #[cfg(test)]
    #[test]
    fn a_reused_id_does_not_stop_the_desktop() {
        // 20 started this program (21) and a browser (22). 11 and 12 belong to the game.
        let family = [(20, 10), (21, 20), (22, 20), (11, 10), (12, 11), (13, 11)];
        let age = |pid: u32| Some(if pid == 13 { 1 } else { u64::from(pid) + 50 });
        let mut known = HashMap::from([(10, None)]);
        add_children(&mut known, &[21, 20], &family, age);
        let mut found: Vec<u32> = known.into_keys().collect();
        found.sort_unstable();
        assert_eq!(found, [10, 11, 12]);

        let own = std::process::id();
        let line = ourselves(own, &links());
        assert!(line.len() > 1 && line[0] == own, "{line:?}");
    }

    #[cfg(test)]
    pub fn family(pid: u32) -> Vec<u32> {
        super::descendants(&[pid], &links())
            .into_iter()
            .filter(|pid| alive(*pid))
            .collect()
    }
}

#[cfg(unix)]
mod stop {
    use std::time::{Duration, Instant};

    /// How long a program has to close by itself before it is ended.
    const PATIENCE: Duration = if cfg!(target_os = "macos") {
        // A Mac port that is ended in the middle of its work can hang the graphics chip.
        Duration::from_secs(8)
    } else {
        Duration::from_millis(700)
    };
    const GIVE_UP: Duration = if cfg!(target_os = "macos") {
        Duration::from_secs(14)
    } else {
        Duration::from_secs(4)
    };

    struct Entry {
        pid: u32,
        parent: u32,
        group: u32,
        ended: bool,
    }

    #[cfg(target_os = "macos")]
    fn table() -> Vec<Entry> {
        let Ok(output) = std::process::Command::new("/bin/ps")
            .args(["-axo", "pid=,ppid=,pgid=,stat="])
            .output()
        else {
            return Vec::new();
        };
        String::from_utf8_lossy(&output.stdout)
            .lines()
            .filter_map(|line| {
                let mut fields = line.split_whitespace();
                Some(Entry {
                    pid: fields.next()?.parse().ok()?,
                    parent: fields.next()?.parse().ok()?,
                    group: fields.next()?.parse().ok()?,
                    ended: fields.next()?.starts_with('Z'),
                })
            })
            .collect()
    }

    #[cfg(target_os = "linux")]
    fn table() -> Vec<Entry> {
        let Ok(entries) = std::fs::read_dir("/proc") else {
            return Vec::new();
        };
        entries
            .flatten()
            .filter_map(|entry| {
                let pid = entry.file_name().to_str()?.parse::<u32>().ok()?;
                let stat = std::fs::read_to_string(entry.path().join("stat")).ok()?;
                let mut fields = stat[stat.rfind(')')? + 1..].split_whitespace();
                let state = fields.next()?;
                Some(Entry {
                    pid,
                    parent: fields.next()?.parse().ok()?,
                    group: fields.next()?.parse().ok()?,
                    ended: matches!(state, "Z" | "X"),
                })
            })
            .collect()
    }

    fn signal(pids: &[u32], flag: &str) {
        // The kill of a Mac does not know "--", and process ids are never negative here.
        let _ = std::process::Command::new("kill")
            .arg(flag)
            .args(pids.iter().map(u32::to_string))
            .stderr(std::process::Stdio::null())
            .status();
    }

    /// What still runs of these processes: themselves, their children, and whatever is left in a
    /// process group one of them led (children keep the group when their parent has ended).
    fn left(known: &mut Vec<u32>, roots: &[u32], own: u32) -> Vec<u32> {
        let table = table();
        let links: Vec<(u32, u32)> = table
            .iter()
            .map(|entry| (entry.pid, entry.parent))
            .collect();
        for entry in &table {
            if roots.contains(&entry.group) && !known.contains(&entry.pid) {
                known.push(entry.pid);
            }
        }
        let more = super::descendants(known, &links);
        known.extend(more);
        known.retain(|pid| *pid != own);
        table
            .iter()
            .filter(|entry| !entry.ended && known.contains(&entry.pid))
            .map(|entry| entry.pid)
            .collect()
    }

    /// A process and everything it started that still runs.
    #[cfg(not(target_os = "windows"))]
    pub fn family(pid: u32) -> Vec<u32> {
        left(&mut vec![pid], &[pid], std::process::id())
    }

    pub fn processes(roots: &[u32], own: u32) -> Result<(), String> {
        let mut known = roots.to_vec();
        let begun = Instant::now();
        let mut asked = false;
        loop {
            let left = left(&mut known, roots, own);
            if left.is_empty() {
                return Ok(());
            }
            let waited = begun.elapsed();
            if waited > GIVE_UP {
                return Err("The game was told to close, but the system is still waiting for it. This happens when the graphics driver hangs. Give it a moment and try again.".to_owned());
            }
            if waited > PATIENCE {
                signal(&left, "-KILL");
            } else if !asked {
                signal(&left, "-TERM");
                asked = true;
            }
            std::thread::sleep(Duration::from_millis(40));
        }
    }
}

/// Freezes a process and its threads without killing it.
pub fn suspend_process(pid: u32) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        win_suspend::call(pid, true)
    }
    #[cfg(unix)]
    {
        signal_process(pid, "STOP")
    }
}

/// Resumes a process frozen with [`suspend_process`].
pub fn resume_process(pid: u32) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        win_suspend::call(pid, false)
    }
    #[cfg(unix)]
    {
        signal_process(pid, "CONT")
    }
}

#[cfg(target_os = "windows")]
#[allow(unsafe_code)]
mod win_focus {
    use windows_sys::Win32::Foundation::{CloseHandle, HWND, INVALID_HANDLE_VALUE, LPARAM};
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW,
        TH32CS_SNAPPROCESS,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        BringWindowToTop, EnumWindows, GetClassNameW, GetForegroundWindow, GetWindowTextLengthW,
        GetWindowThreadProcessId, IsIconic, IsWindowVisible, SW_MINIMIZE, SW_RESTORE,
        SetForegroundWindow, ShowWindow, ShowWindowAsync,
    };

    fn process_tree(root: u32) -> Vec<u32> {
        let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
        if snapshot.is_null() || snapshot == INVALID_HANDLE_VALUE {
            return vec![root];
        }
        let mut edges: Vec<(u32, u32)> = Vec::new();
        let mut entry = PROCESSENTRY32W {
            dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        let mut walking = unsafe { Process32FirstW(snapshot, &mut entry) } != 0;
        while walking {
            edges.push((entry.th32ProcessID, entry.th32ParentProcessID));
            walking = unsafe { Process32NextW(snapshot, &mut entry) } != 0;
        }
        unsafe {
            CloseHandle(snapshot);
        }
        let mut targets = vec![root];
        let mut index = 0;
        while index < targets.len() {
            let parent = targets[index];
            index += 1;
            for &(pid, ppid) in &edges {
                if ppid == parent && !targets.contains(&pid) {
                    targets.push(pid);
                }
            }
        }
        targets
    }

    struct Search {
        targets: Vec<u32>,
        found: HWND,
    }

    unsafe extern "system" fn visit(hwnd: HWND, lparam: LPARAM) -> i32 {
        let search = unsafe { &mut *(lparam as *mut Search) };
        if unsafe { IsWindowVisible(hwnd) } == 0 || unsafe { GetWindowTextLengthW(hwnd) } == 0 {
            return 1;
        }
        let mut class = [0u16; 64];
        let class_len = unsafe { GetClassNameW(hwnd, class.as_mut_ptr(), class.len() as i32) };
        if class_len > 0
            && String::from_utf16_lossy(&class[..class_len as usize])
                .to_ascii_lowercase()
                .contains("console")
        {
            return 1;
        }
        let mut pid = 0u32;
        unsafe {
            GetWindowThreadProcessId(hwnd, &mut pid);
        }
        if search.targets.contains(&pid) {
            search.found = hwnd;
            return 0;
        }
        1
    }

    /// The visible window of a process or anything it started: wrapper ports run the game as a
    /// child, so the foreground window wins over the first one found.
    pub fn game_window(pid: u32) -> Option<HWND> {
        let targets = process_tree(pid);
        // SAFETY: read-only queries; the out pointer is valid for the call.
        let foreground = unsafe {
            let window = GetForegroundWindow();
            let mut owner = 0u32;
            if !window.is_null() {
                GetWindowThreadProcessId(window, &mut owner);
            }
            (owner != 0 && targets.contains(&owner)).then_some(window)
        };
        if foreground.is_some() {
            return foreground;
        }
        let mut search = Search {
            targets,
            found: std::ptr::null_mut(),
        };
        // SAFETY: EnumWindows only invokes `visit` during this call, and `lparam` points at the
        // live Search on this stack frame; found is a window handle returned by EnumWindows.
        unsafe {
            EnumWindows(Some(visit), (&mut search as *mut Search) as LPARAM);
        }
        (!search.found.is_null()).then_some(search.found)
    }

    pub fn minimize(pid: u32) -> bool {
        // SAFETY: only posts to the thread that owns the window, which was just enumerated.
        game_window(pid).is_some_and(|window| unsafe { ShowWindowAsync(window, SW_MINIMIZE) } != 0)
    }

    pub fn focus(pid: u32) -> bool {
        let Some(window) = game_window(pid) else {
            return false;
        };
        // SAFETY: plain window requests on a handle that was just enumerated.
        unsafe {
            // Restoring a window that is not minimised would drop a maximised game out of it.
            if IsIconic(window) != 0 {
                ShowWindow(window, SW_RESTORE);
            }
            BringWindowToTop(window);
            SetForegroundWindow(window) != 0
        }
    }
}

/// Hides a game and brings it back the way Cmd-H does, which needs no permission from the player.
#[cfg(target_os = "macos")]
mod mac_window {
    use objc2_app_kit::{NSApplicationActivationOptions, NSRunningApplication};

    fn each(pid: u32, act: impl Fn(&NSRunningApplication) -> bool) -> bool {
        let mut any = false;
        for pid in super::stop::family(pid) {
            if let Some(app) = i32::try_from(pid)
                .ok()
                .and_then(NSRunningApplication::runningApplicationWithProcessIdentifier)
            {
                any |= act(&app);
            }
        }
        any
    }

    pub fn hide(pid: u32) -> bool {
        each(pid, |app| app.hide())
    }

    pub fn show(pid: u32) -> bool {
        each(pid, |app| {
            app.unhide();
            app.activateWithOptions(NSApplicationActivationOptions::ActivateAllWindows)
        })
    }
}

/// Asks the window manager about a game's window. Proton games have an X11 window on Wayland too.
#[cfg(target_os = "linux")]
mod x11_window {
    use std::sync::atomic::{AtomicU32, Ordering};
    use x11rb::connection::Connection;
    use x11rb::protocol::xproto::{AtomEnum, ClientMessageEvent, ConnectionExt, EventMask, Window};

    /// The window minimized last, to bring back that same one.
    static MINIMIZED: AtomicU32 = AtomicU32::new(0);

    /// Minimizes the window of `pid` or of anything it started, or brings it back.
    pub fn change(pid: u32, minimize: bool) -> Option<()> {
        let (conn, screen) = x11rb::connect(None).ok()?;
        let root = conn.setup().roots.get(screen)?.root;
        let atom = |name: &[u8]| Some(conn.intern_atom(false, name).ok()?.reply().ok()?.atom);
        let read = |window: Window, name: &[u8]| -> Option<Vec<u32>> {
            let property = atom(name)?;
            let reply = conn
                .get_property(false, window, property, AtomEnum::ANY, 0, 1024)
                .ok()?
                .reply()
                .ok()?;
            Some(reply.value32()?.collect())
        };
        let of_game = || {
            let family = super::stop::family(pid);
            read(root, b"_NET_CLIENT_LIST")?.into_iter().find(|window| {
                read(*window, b"_NET_WM_PID")
                    .and_then(|owner| owner.first().copied())
                    .is_some_and(|owner| family.contains(&owner))
            })
        };
        let window = if minimize {
            // Wine lets go of the programs it starts, so the game may no longer count as ours.
            // The launcher is not in front here: the window that is, is the game.
            of_game().or_else(|| {
                read(root, b"_NET_ACTIVE_WINDOW")?
                    .first()
                    .copied()
                    .filter(|window| *window != 0)
            })?
        } else {
            Some(MINIMIZED.load(Ordering::Relaxed))
                .filter(|window| *window != 0)
                .or_else(of_game)?
        };
        if minimize {
            MINIMIZED.store(window, Ordering::Relaxed);
        }
        let (name, data): (&[u8], [u32; 5]) = if minimize {
            // 3 is IconicState.
            (b"WM_CHANGE_STATE", [3, 0, 0, 0, 0])
        } else {
            // 2 says that the user asked for it.
            (b"_NET_ACTIVE_WINDOW", [2, 0, 0, 0, 0])
        };
        let event = ClientMessageEvent::new(32, window, atom(name)?, data);
        conn.send_event(
            false,
            root,
            EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY,
            event,
        )
        .ok()?
        .check()
        .ok()
    }
}

/// Minimizes the window of a running game. False when it was not found.
pub fn minimize_game_window(pid: u32) -> bool {
    #[cfg(target_os = "windows")]
    return pid != 0 && win_focus::minimize(pid);
    #[cfg(target_os = "linux")]
    return pid != 0 && x11_window::change(pid, true).is_some();
    #[cfg(target_os = "macos")]
    return pid != 0 && mac_window::hide(pid);
}

/// Brings a minimized game back to the front.
pub fn restore_game_window(pid: u32) {
    #[cfg(target_os = "linux")]
    if pid != 0 {
        x11_window::change(pid, false);
    }
    #[cfg(target_os = "macos")]
    if pid != 0 {
        mac_window::show(pid);
    }
    #[cfg(target_os = "windows")]
    focus_game_window(pid);
}

/// Brings a newly launched game's window to the foreground once it appears. Best effort and
/// non-blocking: a short background thread polls for the window on Windows; Linux window
/// managers focus the game when it maps once the launcher does not steal focus back.
pub fn focus_game_window(pid: u32) {
    if pid == 0 {
        return;
    }
    #[cfg(target_os = "windows")]
    std::thread::spawn(move || {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
        loop {
            if win_focus::focus(pid) {
                break;
            }
            if std::time::Instant::now() >= deadline {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(250));
        }
    });
    #[cfg(not(target_os = "windows"))]
    let _ = pid;
}

#[cfg(target_os = "windows")]
#[allow(unsafe_code)]
mod win_suspend {
    use core::ffi::c_void;

    const PROCESS_SUSPEND_RESUME: u32 = 0x0800;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn OpenProcess(desired_access: u32, inherit_handle: i32, process_id: u32) -> *mut c_void;
        fn CloseHandle(handle: *mut c_void) -> i32;
    }

    #[link(name = "ntdll")]
    unsafe extern "system" {
        fn NtSuspendProcess(process_handle: *mut c_void) -> i32;
        fn NtResumeProcess(process_handle: *mut c_void) -> i32;
    }

    // SAFETY: OpenProcess gives a handle owned by this call and closed before returning; the
    // ntdll calls only use that live handle.
    #[allow(unsafe_code)]
    pub fn call(pid: u32, suspend: bool) -> Result<(), String> {
        let handle = unsafe { OpenProcess(PROCESS_SUSPEND_RESUME, 0, pid) };
        if handle.is_null() {
            return Err(format!("could not open process {pid}"));
        }
        let status = unsafe {
            if suspend {
                NtSuspendProcess(handle)
            } else {
                NtResumeProcess(handle)
            }
        };
        unsafe { CloseHandle(handle) };
        if status >= 0 {
            Ok(())
        } else {
            Err(format!(
                "could not {} process {pid} (status 0x{:08X})",
                if suspend { "suspend" } else { "resume" },
                status as u32
            ))
        }
    }
}

#[cfg(unix)]
fn signal_process(pid: u32, signal: &str) -> Result<(), String> {
    // kill(2) treats 0 as the caller's group and wraps -1 to every process; reject both.
    if pid == 0 || pid > i32::MAX as u32 {
        return Err(format!("process {pid} could not be signalled"));
    }
    let status = std::process::Command::new("kill")
        .args(["-s", signal, &pid.to_string()])
        .status()
        .map_err(|error| format!("could not signal process {pid}: {error}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("process {pid} could not be signalled"))
    }
}

/// The Desktop folder Windows itself uses, wherever OneDrive or the player moved it.
#[cfg(target_os = "windows")]
#[allow(unsafe_code)]
fn known_desktop() -> Option<PathBuf> {
    use std::os::windows::ffi::OsStringExt;
    use windows_sys::Win32::System::Com::CoTaskMemFree;
    use windows_sys::Win32::UI::Shell::{FOLDERID_Desktop, SHGetKnownFolderPath};
    let mut raw: *mut u16 = std::ptr::null_mut();
    // SAFETY: on success `raw` is a NUL-terminated string owned by the shell allocator, copied
    // before it is freed; CoTaskMemFree also has to run on failure and accepts null.
    let path = unsafe {
        let status = SHGetKnownFolderPath(&FOLDERID_Desktop, 0, std::ptr::null_mut(), &mut raw);
        let path = (status == 0 && !raw.is_null()).then(|| {
            let length = (0..).take_while(|&at| *raw.add(at) != 0).count();
            PathBuf::from(std::ffi::OsString::from_wide(std::slice::from_raw_parts(
                raw, length,
            )))
        });
        CoTaskMemFree(raw as _);
        path
    };
    path.filter(|path| path.is_dir())
}

fn desktop_dir() -> Option<PathBuf> {
    #[cfg(target_os = "windows")]
    {
        if let Some(path) = known_desktop() {
            return Some(path);
        }
        let profile = env::var_os("USERPROFILE")?;
        let candidates = [
            PathBuf::from(&profile).join("Desktop"),
            PathBuf::from(&profile).join("OneDrive").join("Desktop"),
        ];
        candidates.into_iter().find(|path| path.is_dir())
    }
    #[cfg(target_os = "linux")]
    {
        let home = env::var_os("HOME")
            .filter(|value| !value.is_empty())
            .map(PathBuf::from)?;
        if let Some(explicit) = env::var_os("XDG_DESKTOP_DIR").filter(|value| !value.is_empty()) {
            let path = PathBuf::from(explicit);
            return Some(if path.is_absolute() {
                path
            } else {
                home.join(path)
            });
        }
        // Localized desktops point XDG_DESKTOP_DIR at e.g. ~/Schreibtisch in user-dirs.dirs.
        if let Some(path) = desktop_from_user_dirs(&xdg_config_text(&home), &home) {
            return Some(path);
        }
        Some(home.join("Desktop"))
    }
    #[cfg(target_os = "macos")]
    {
        env::var_os("HOME")
            .filter(|value| !value.is_empty())
            .map(|home| PathBuf::from(home).join("Desktop"))
    }
}

#[cfg(target_os = "linux")]
fn xdg_config_text(home: &Path) -> String {
    let config = env::var_os("XDG_CONFIG_HOME")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| home.join(".config"))
        .join("user-dirs.dirs");
    std::fs::read_to_string(config).unwrap_or_default()
}

#[cfg(any(target_os = "linux", test))]
fn desktop_from_user_dirs(text: &str, home: &Path) -> Option<PathBuf> {
    for line in text.lines() {
        let Some(value) = line.trim().strip_prefix("XDG_DESKTOP_DIR=") else {
            continue;
        };
        let value = value.trim().trim_matches('"');
        let expanded = value.replace("$HOME", &home.to_string_lossy());
        let path = PathBuf::from(expanded);
        if path.is_absolute() {
            return Some(path);
        }
    }
    None
}

/// Whether Windows lets this program see the frames of other ones. Administrators may, and members
/// of the group "Performance Log Users" from the next time they sign in.
#[cfg(target_os = "windows")]
#[allow(unsafe_code)]
pub fn may_read_frames() -> bool {
    use windows_sys::Win32::Security::{
        CheckTokenMembership, CreateWellKnownSid, SECURITY_MAX_SID_SIZE,
        WinBuiltinPerfLoggingUsersSid,
    };
    use windows_sys::Win32::UI::Shell::IsUserAnAdmin;
    // Aligned like the structure Windows writes here.
    let mut sid = [0u32; SECURITY_MAX_SID_SIZE as usize / 4];
    let mut size = size_of_val(&sid) as u32;
    let mut member = 0;
    let sid_ptr = sid.as_mut_ptr().cast();
    // SAFETY: the buffer has the largest size an identifier can have, and both outlive the calls.
    unsafe {
        IsUserAnAdmin() != 0
            || (CreateWellKnownSid(
                WinBuiltinPerfLoggingUsersSid,
                std::ptr::null_mut(),
                sid_ptr,
                &mut size,
            ) != 0
                && CheckTokenMembership(std::ptr::null_mut(), sid_ptr, &mut member) != 0
                && member != 0)
    }
}

/// Whether the person using this PC can say yes to a Windows administrator prompt. Without
/// administrator rights the prompt asks for the password of someone who has them.
#[cfg(target_os = "windows")]
#[allow(unsafe_code)]
pub fn is_administrator() -> bool {
    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
    use windows_sys::Win32::Security::{
        GetTokenInformation, TOKEN_QUERY, TokenElevationType, TokenElevationTypeDefault,
    };
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
    use windows_sys::Win32::UI::Shell::IsUserAnAdmin;
    let mut kind = TokenElevationTypeDefault;
    // SAFETY: the token is closed after its only use, and the value read is one i32.
    unsafe {
        let mut token: HANDLE = std::ptr::null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) != 0 {
            let mut read = 0;
            GetTokenInformation(
                token,
                TokenElevationType,
                (&raw mut kind).cast(),
                size_of_val(&kind) as u32,
                &mut read,
            );
            CloseHandle(token);
        }
        // An administrator's normal programs run with a reduced copy of their rights.
        kind != TokenElevationTypeDefault || IsUserAnAdmin() != 0
    }
}

#[cfg(not(target_os = "windows"))]
pub fn is_administrator() -> bool {
    true
}

pub fn app_local_root() -> PathBuf {
    let mut candidates = Vec::new();
    #[cfg(target_os = "linux")]
    if let Some(appdir) = env::var_os("APPDIR").filter(|value| !value.is_empty()) {
        candidates.push(PathBuf::from(appdir));
    }
    if let Ok(exe) = env::current_exe()
        && let Some(dir) = exe.parent()
    {
        candidates.push(dir.to_path_buf());
    }
    resolve_local_root(&candidates, &data_home())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn desktop_user_dirs_reads_localized_xdg_desktop() {
        let home = std::env::temp_dir().join("vl-user-dirs-home");
        let text = "[defaults]\nXDG_DOWNLOAD_DIR=\"$HOME/Downloads\"\n";
        assert_eq!(desktop_from_user_dirs(text, &home), None);
        let text = "XDG_DESKTOP_DIR=\"$HOME/Schreibtisch\"\n";
        assert_eq!(
            desktop_from_user_dirs(text, &home),
            Some(home.join("Schreibtisch"))
        );
    }

    #[test]
    fn suspend_and_resume_a_child_process() {
        #[cfg(target_os = "windows")]
        let mut child = std::process::Command::new("cmd")
            .args(["/C", "ping -n 6 127.0.0.1 > nul"])
            .spawn()
            .expect("spawn child");
        #[cfg(unix)]
        let mut child = std::process::Command::new("sleep")
            .arg("5")
            .spawn()
            .expect("spawn child");

        std::thread::sleep(Duration::from_millis(150));
        let pid = child.id();
        assert_eq!(suspend_process(pid), Ok(()));
        assert_eq!(resume_process(pid), Ok(()));
        assert!(suspend_process(u32::MAX).is_err());

        let _ = child.kill();
        let _ = child.wait();
    }

    #[test]
    fn descendants_are_found_below_a_parent_that_is_gone() {
        // 10 has ended: only its children still name it.
        let links = [(11, 10), (12, 11), (20, 1), (21, 20)];
        let mut found = descendants(&[10], &links);
        found.sort_unstable();
        assert_eq!(found, [11, 12]);
        assert!(stop_processes(&[]).is_err());
        assert!(stop_processes(&[0, std::process::id()]).is_err());
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn stopping_reaches_a_game_whose_starter_has_already_ended() {
        let mut starter = command("cmd")
            .args(["/C", "start", "/B", "ping", "-n", "30", "127.0.0.1"])
            .stdout(std::process::Stdio::null())
            .spawn()
            .expect("spawn starter");
        let pid = starter.id();
        starter.wait().expect("the starter ends by itself");
        assert!(!stop::family(pid).is_empty(), "the child goes on");
        assert_eq!(stop_process_tree(pid), Ok(()));
        assert!(stop::family(pid).is_empty());
        // Nothing left to stop is not an error.
        assert_eq!(stop_process_tree(pid), Ok(()));
    }

    #[cfg(unix)]
    #[test]
    fn stopping_reaches_a_game_whose_starter_has_already_ended() {
        let mut command = std::process::Command::new("sh");
        command.args(["-c", "sleep 30 & echo $!"]);
        command.stdout(std::process::Stdio::piped());
        isolate_process_group(&mut command);
        let mut starter = command.spawn().expect("spawn starter");
        let pid = starter.id();
        let mut line = String::new();
        std::io::BufRead::read_line(
            &mut std::io::BufReader::new(starter.stdout.take().expect("pipe")),
            &mut line,
        )
        .expect("the child's id");
        starter.wait().expect("the starter ends by itself");
        assert_eq!(stop_process_tree(pid), Ok(()));
        let stat = std::fs::read_to_string(format!("/proc/{}/stat", line.trim()));
        assert!(stat.is_err() || stat.is_ok_and(|text| text.contains(") Z")));
    }

    #[cfg(unix)]
    #[test]
    fn stop_process_tree_ends_an_isolated_child_group() {
        let mut command = std::process::Command::new("sh");
        command.args(["-c", "sleep 30 & wait"]);
        isolate_process_group(&mut command);
        let mut child = command.spawn().expect("spawn shell group");
        let pid = child.id();
        std::thread::sleep(Duration::from_millis(150));
        assert_eq!(stop_process_tree(pid), Ok(()));
        let status = child.wait().expect("reap child");
        assert!(!status.success(), "child should have been terminated");
        assert!(
            !Path::new(&format!("/proc/{pid}")).exists(),
            "child should be gone"
        );
    }
}
