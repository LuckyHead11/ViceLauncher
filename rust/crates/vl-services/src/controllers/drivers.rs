//! Virtual-input driver checks and installers for Windows (ViGEmBus + HidHide) and Linux (uinput).

use crate::progress::Reporter;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DriverStatus {
    pub id: &'static str,
    pub title: String,
    pub ok: bool,
    pub installable: bool,
    pub detail: String,
    pub action: Option<String>,
    pub note: String,
}

#[cfg(target_os = "windows")]
mod platform {
    use super::DriverStatus;
    use crate::controllers::hidhide;
    use crate::progress::Reporter;
    use std::path::PathBuf;

    fn system_root() -> PathBuf {
        std::env::var_os("SystemRoot")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(r"C:\Windows"))
    }

    fn vigem_installed() -> bool {
        system_root()
            .join("System32")
            .join("drivers")
            .join("ViGEmBus.sys")
            .is_file()
    }

    fn vigem_status() -> DriverStatus {
        let ok = vigem_installed();
        DriverStatus {
            id: "vigem",
            title: "ViGEmBus virtual gamepad".to_owned(),
            ok,
            installable: !ok,
            detail: if ok {
                "Installed. Remapped buttons and controllers that games do not know reach them as an Xbox pad."
                    .to_owned()
            } else {
                "Not installed. Needed so games see remapped buttons, and controllers they do not know by themselves."
                    .to_owned()
            },
            action: (!ok).then(|| "Install ViGEmBus".to_owned()),
            note: "PS5 and Xbox controllers use Windows' built-in drivers. Switch 2 controllers connect over Bluetooth LE (via switch2controllerpc's protocol).".to_owned(),
        }
    }

    fn hidhide_status() -> DriverStatus {
        let ok = hidhide::installed();
        DriverStatus {
            id: "hidhide",
            title: "HidHide (hide physical pad)".to_owned(),
            ok,
            installable: !ok,
            detail: if ok {
                "Installed. While remaps are loaded the physical pad is hidden from games, so a swapped button replaces the original instead of sending both."
                    .to_owned()
            } else {
                "Not installed. Games still see the physical pad while remaps run, so a swapped button sends both buttons. Install HidHide to replace them."
                    .to_owned()
            },
            action: (!ok).then(|| "Install HidHide".to_owned()),
            note: "HidHide is a signed filter driver from Nefarius. A reboot may be needed after installing.".to_owned(),
        }
    }

    pub fn statuses() -> Vec<DriverStatus> {
        vec![vigem_status(), hidhide_status()]
    }

    pub fn installed(id: &str) -> bool {
        match id {
            "vigem" => vigem_installed(),
            "hidhide" => hidhide::installed(),
            _ => false,
        }
    }

    fn has_winget() -> bool {
        vl_platform::command("winget")
            .arg("--version")
            .output()
            .map(|out| out.status.success())
            .unwrap_or(false)
    }

    fn winget_install(package: &str, progress: &Reporter) -> Result<(), String> {
        progress.progress(None, format!("Installing {package} with winget…"));
        let output = vl_platform::command("winget")
            .args([
                "install",
                "--id",
                package,
                "--exact",
                "--silent",
                "--accept-package-agreements",
                "--accept-source-agreements",
                "--disable-interactivity",
            ])
            .output()
            .map_err(|error| format!("could not run winget: {error}"))?;
        let text = format!(
            "{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        for line in text.lines().filter(|line| !line.trim().is_empty()).take(40) {
            progress.log(line.trim());
        }
        if output.status.success() {
            Ok(())
        } else {
            Err(format!("winget exited with {}", output.status))
        }
    }

    fn latest_asset(repo: &str, matches: impl Fn(&str) -> bool) -> Result<String, String> {
        let release = crate::net::get_json(
            &format!("https://api.github.com/repos/{repo}/releases/latest"),
            None,
        )?;
        release
            .get("assets")
            .and_then(|assets| assets.as_array())
            .and_then(|assets| {
                assets.iter().find_map(|asset| {
                    let name = asset.get("name").and_then(|v| v.as_str())?;
                    if !matches(name) {
                        return None;
                    }
                    asset
                        .get("browser_download_url")
                        .and_then(|v| v.as_str())
                        .map(str::to_owned)
                })
            })
            .ok_or_else(|| format!("no matching installer asset was listed for {repo}"))
    }

    fn download(url: &str, file_name: &str, progress: &Reporter) -> Result<PathBuf, String> {
        let target = std::env::temp_dir().join(file_name);
        progress.progress(None, format!("Downloading {file_name}…"));
        crate::net::download_to(url, &target, None, &mut |done, total| {
            let percent = total
                .filter(|total| *total > 0)
                .map(|total| done as f64 / total as f64 * 100.0);
            progress.progress(percent, format!("Downloading {file_name}…"));
        })?;
        Ok(target)
    }

    fn run_elevated(script: &str, progress: &Reporter) -> Result<(), String> {
        progress.progress(None, "Waiting for the Windows administrator prompt…");
        let status = vl_platform::command("powershell")
            .args(["-NoProfile", "-NonInteractive", "-Command", script])
            .status()
            .map_err(|error| format!("could not start the installer: {error}"))?;
        if status.success() {
            Ok(())
        } else {
            Err("the installer did not finish".to_owned())
        }
    }

    fn install_vigem(progress: &Reporter) -> Result<String, String> {
        if vigem_installed() {
            return Ok("ViGEmBus is already installed.".to_owned());
        }
        let mut last_error = String::new();
        if has_winget() {
            match winget_install("ViGEm.ViGEmBus", progress) {
                Ok(()) => {}
                Err(error) => {
                    progress.log(format!("winget could not install ViGEmBus: {error}"));
                    last_error = error;
                }
            }
        } else {
            last_error = "winget is not available".to_owned();
        }
        if !vigem_installed() {
            let url = latest_asset("nefarius/ViGEmBus", |name| {
                let lower = name.to_ascii_lowercase();
                lower.starts_with("vigembus_") && lower.ends_with(".exe")
            })?;
            let exe = download(&url, "ViGEmBus_setup.exe", progress)?;
            let script = format!(
                "Start-Process -FilePath \"{}\" -Verb RunAs -Wait",
                exe.display()
            );
            run_elevated(&script, progress).map_err(|error| {
                format!(
                    "{error} ({last_error}). Install ViGEmBus manually from https://github.com/nefarius/ViGEmBus/releases, then check again."
                )
            })?;
        }
        if vigem_installed() {
            Ok("ViGEmBus installed. The virtual controller is ready.".to_owned())
        } else {
            Err("The installer finished but ViGEmBus is still not detected. Restart Windows or reinstall it from https://github.com/nefarius/ViGEmBus/releases.".to_owned())
        }
    }

    fn install_hidhide(progress: &Reporter) -> Result<String, String> {
        if hidhide::installed() {
            return Ok("HidHide is already installed.".to_owned());
        }
        let mut last_error = String::new();
        if has_winget() {
            match winget_install("Nefarius.HidHide", progress) {
                Ok(()) => {}
                Err(error) => {
                    progress.log(format!("winget could not install HidHide: {error}"));
                    last_error = error;
                }
            }
        } else {
            last_error = "winget is not available".to_owned();
        }
        if !hidhide::installed() {
            let url = latest_asset("nefarius/HidHide", |name| {
                let lower = name.to_ascii_lowercase();
                lower.starts_with("hidhide_") && lower.ends_with("_x64.exe")
            })?;
            let exe = download(&url, "HidHide_x64.exe", progress)?;
            let script = format!(
                "Start-Process -FilePath \"{}\" -Verb RunAs -Wait",
                exe.display()
            );
            run_elevated(&script, progress).map_err(|error| {
                format!(
                    "{error} ({last_error}). Install HidHide manually from https://github.com/nefarius/HidHide/releases, then check again."
                )
            })?;
        }
        if hidhide::installed() {
            Ok("HidHide installed. Reboot Windows if asked, then remaps replace the physical buttons.".to_owned())
        } else {
            Err("The installer finished but HidHide is still not detected. Restart Windows or install it from https://github.com/nefarius/HidHide/releases.".to_owned())
        }
    }

    pub fn install(id: &str, progress: &Reporter) -> Result<String, String> {
        match id {
            "vigem" => install_vigem(progress),
            "hidhide" => install_hidhide(progress),
            other => Err(format!("Unknown driver: {other}")),
        }
    }
}

#[cfg(target_os = "linux")]
mod platform {
    use super::DriverStatus;
    use crate::progress::Reporter;
    use std::fs;
    use std::io::Write as _;
    use std::path::Path;

    pub fn installed(id: &str) -> bool {
        if id != "uinput" {
            return false;
        }
        let path = Path::new("/dev/uinput");
        path.exists()
            && fs::OpenOptions::new()
                .write(true)
                .open(path)
                .map(|mut file| file.flush().is_ok())
                .unwrap_or(false)
    }

    fn module_loaded() -> bool {
        fs::read_to_string("/proc/misc")
            .map(|text| text.lines().any(|line| line.contains("uinput")))
            .unwrap_or(false)
            || Path::new("/sys/module/uinput").exists()
    }

    fn switch2_note() -> String {
        "Switch 2 Pro connects over Bluetooth LE directly from ViceLauncher. Put it in pairing mode to pair."
            .to_owned()
    }

    pub fn statuses() -> Vec<DriverStatus> {
        let path = Path::new("/dev/uinput");
        let (ok, detail, action) = if installed("uinput") {
            (
                true,
                "uinput is ready. Virtual gamepad and keyboard output are available.".to_owned(),
                None,
            )
        } else if path.exists() {
            (
                false,
                "uinput exists but this user cannot write to /dev/uinput. Install the udev rule to allow virtual input."
                    .to_owned(),
                Some("Fix uinput access".to_owned()),
            )
        } else if module_loaded() {
            (
                false,
                "/dev/uinput is missing even though the module is loaded. Install the udev rule and reload udev."
                    .to_owned(),
                Some("Fix uinput access".to_owned()),
            )
        } else {
            (
                false,
                "The uinput kernel module is not loaded. Install loads it and adds the udev rule."
                    .to_owned(),
                Some("Enable uinput".to_owned()),
            )
        };
        vec![DriverStatus {
            id: "uinput",
            title: "uinput virtual gamepad".to_owned(),
            ok,
            installable: !ok,
            detail,
            action,
            note: switch2_note(),
        }]
    }

    pub fn install(id: &str, progress: &Reporter) -> Result<String, String> {
        if id != "uinput" {
            return Err(format!("Unknown driver: {id}"));
        }
        super::super::linux::enable_uinput(progress)
    }
}

#[cfg(not(any(target_os = "windows", target_os = "linux")))]
mod platform {
    use super::DriverStatus;
    use crate::progress::Reporter;

    pub fn statuses() -> Vec<DriverStatus> {
        vec![DriverStatus {
            id: "virtual",
            title: "Virtual gamepad".to_owned(),
            ok: true,
            installable: false,
            detail: "Mac ports read your controller themselves, so nothing has to be set up."
                .to_owned(),
            action: None,
            note: "Connect it in System Settings, Bluetooth.".to_owned(),
        }]
    }

    pub fn installed(_id: &str) -> bool {
        false
    }

    pub fn install(_id: &str, _progress: &Reporter) -> Result<String, String> {
        Err("Virtual controllers are only supported on Windows and Linux.".to_owned())
    }
}

pub fn statuses() -> Vec<DriverStatus> {
    platform::statuses()
}

pub fn installed(id: &str) -> bool {
    platform::installed(id)
}

pub fn install(id: &str, progress: &Reporter) -> Result<String, String> {
    platform::install(id, progress)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn statuses_have_ids_and_actions_only_when_missing() {
        let statuses = statuses();
        assert!(!statuses.is_empty());
        let mut seen = std::collections::HashSet::new();
        for status in statuses {
            assert!(!status.title.is_empty());
            assert!(!status.detail.is_empty());
            assert!(!status.note.is_empty());
            assert!(seen.insert(status.id));
            assert_eq!(status.action.is_some(), !status.ok && status.installable);
        }
    }
}
