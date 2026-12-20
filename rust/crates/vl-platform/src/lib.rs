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
