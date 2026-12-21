//! Operating-system boundary for ViceLauncher.

use std::env;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Os {
    Windows,
    Linux,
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

#[cfg(not(any(target_os = "windows", target_os = "linux")))]
compile_error!("ViceLauncher targets Windows and Linux");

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
    #[cfg(target_os = "linux")]
    {
        std::process::Command::new("xdg-open")
            .arg(path)
            .spawn()
            .map(|_| ())
            .map_err(|error| format!("could not open {}: {error}", path.display()))
    }
}

/// Opens an http(s) URL in the default browser.
pub fn open_url(url: &str) -> Result<(), String> {
    let url = url.trim();
    if !url.starts_with("https://") && !url.starts_with("http://") {
        return Err(format!("not a web link: {url}"));
    }
    #[cfg(target_os = "windows")]
    {
        std::process::Command::new("cmd")
            .args(["/C", "start", "", url])
            .spawn()
            .map(|_| ())
            .map_err(|error| format!("could not open {url}: {error}"))
    }
    #[cfg(target_os = "linux")]
    {
        std::process::Command::new("xdg-open")
            .arg(url)
            .spawn()
            .map(|_| ())
            .map_err(|error| format!("could not open {url}: {error}"))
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
        let status = std::process::Command::new("powershell")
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
        let file = desktop.join(format!("{safe}.desktop"));
        let body = format!(
            "[Desktop Entry]\nType=Application\nName={safe}\nExec=\"{}\" {args}\nPath={}\nTerminal=false\n",
            target.display(),
            working_dir.display()
        );
        std::fs::write(&file, body)
            .map_err(|error| format!("could not write {}: {error}", file.display()))?;
        Ok(file)
    }
}

/// Stops a process and its children.
pub fn stop_process_tree(pid: u32) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        let status = std::process::Command::new("taskkill")
            .args(["/PID", &pid.to_string(), "/T", "/F"])
            .status()
            .map_err(|error| format!("could not stop process {pid}: {error}"))?;
        if status.success() {
            Ok(())
        } else {
            Err(format!("process {pid} could not be stopped"))
        }
    }
    #[cfg(target_os = "linux")]
    {
        std::process::Command::new("kill")
            .args(["-TERM", "--", &format!("-{pid}")])
            .status()
            .map_err(|error| format!("could not stop process {pid}: {error}"))
            .and_then(|status| {
                if status.success() {
                    Ok(())
                } else {
                    Err(format!("process {pid} could not be stopped"))
                }
            })
    }
}

/// Freezes a process and its threads without killing it.
pub fn suspend_process(pid: u32) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        win_suspend::call(pid, true)
    }
    #[cfg(target_os = "linux")]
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
    #[cfg(target_os = "linux")]
    {
        signal_process(pid, "CONT")
    }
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

#[cfg(target_os = "linux")]
fn signal_process(pid: u32, signal: &str) -> Result<(), String> {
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

fn desktop_dir() -> Option<PathBuf> {
    #[cfg(target_os = "windows")]
    {
        let profile = env::var_os("USERPROFILE")?;
        let candidates = [
            PathBuf::from(&profile).join("Desktop"),
            PathBuf::from(&profile).join("OneDrive").join("Desktop"),
        ];
        candidates.into_iter().find(|path| path.is_dir())
    }
    #[cfg(target_os = "linux")]
    {
        let home = env::var_os("HOME")?;
        let path = PathBuf::from(home).join("Desktop");
        path.is_dir().then_some(path)
    }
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
    fn suspend_and_resume_a_child_process() {
        #[cfg(target_os = "windows")]
        let mut child = std::process::Command::new("cmd")
            .args(["/C", "ping -n 6 127.0.0.1 > nul"])
            .spawn()
            .expect("spawn child");
        #[cfg(target_os = "linux")]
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
}
