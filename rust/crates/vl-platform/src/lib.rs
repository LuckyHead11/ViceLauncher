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
