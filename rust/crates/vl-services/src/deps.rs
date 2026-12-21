//! Dependency check + one-click setup (Git, Rust, VC++ runtime, DXC).
//!
//! Checks mirror the Windows client's `Toolchain.cs` / `VcRuntime.cs`. Installs run only on
//! Windows; on Linux they return the distro command to run instead.

use crate::progress::Reporter;
use serde_json::Value;
use std::fs;
use std::path::PathBuf;
use std::process::{Command, Stdio};

#[derive(Clone, Debug, Default)]
pub struct DepItem {
    pub id: String,
    pub name: String,
    pub ok: bool,
    pub detail: String,
    pub installable: bool,
}

const IDS: [&str; 4] = ["git", "rust", "vcredist", "dxc"];

fn dep_name(id: &str) -> &'static str {
    match id {
        "git" => "Git",
        "rust" => "Rust",
        "vcredist" => "Visual C++ runtime",
        "dxc" => "DirectX Shader Compiler",
        _ => "Dependency",
    }
}

fn item(id: &str, ok: bool, detail: impl Into<String>, installable: bool) -> DepItem {
    DepItem {
        id: id.to_owned(),
        name: dep_name(id).to_owned(),
        ok,
        detail: detail.into(),
        installable,
    }
}

fn installable_for(id: &str, winget: bool) -> bool {
    if !cfg!(target_os = "windows") {
        return false;
    }
    match id {
        "git" => winget,
        // Rust falls back to rustup-init.exe; vcredist and dxc download directly.
        "rust" | "vcredist" | "dxc" => true,
        _ => false,
    }
}

/// True when this PC can install `id` automatically.
pub fn can_install(id: &str) -> bool {
    let id = id.trim().to_ascii_lowercase();
    if !IDS.contains(&id.as_str()) {
        return false;
    }
    match id.as_str() {
        "git" if cfg!(target_os = "windows") => has_winget(),
        "rust" | "vcredist" | "dxc" if cfg!(target_os = "windows") => true,
        _ => false,
    }
}

/// Checks the four things a source build / run may need.
pub fn check() -> Vec<DepItem> {
    let winget = cfg!(target_os = "windows") && has_winget();
    vec![
        check_git(winget),
        check_rust(winget),
        check_vcredist(winget),
        check_dxc(winget),
    ]
}

/// Run `program args` without a console window; `Some(stdout)` on exit code 0.
fn probe_all(program: &str, args: &[&str]) -> Option<String> {
    let mut command = Command::new(program);
    command
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000);
    }
    let output = command.output().ok()?;
    if !output.status.success() {
        return None;
    }
    Some(String::from_utf8_lossy(&output.stdout).trim().to_owned())
}

fn probe(program: &str, args: &[&str]) -> Option<String> {
    let text = probe_all(program, args)?;
    let first = text.lines().next().unwrap_or("").trim();
    (!first.is_empty()).then(|| first.to_owned())
}

fn has_winget() -> bool {
    probe("winget", &["--version"]).is_some()
}

// ------------------------------------------------------------------------------------ checks

fn check_git(winget: bool) -> DepItem {
    match find_git_version() {
        Some(version) => item("git", true, version, installable_for("git", winget)),
        None => item(
            "git",
            false,
            missing_detail("git", "Not found on PATH."),
            installable_for("git", winget),
        ),
    }
}

fn find_git_version() -> Option<String> {
    if let Some(line) = probe("git", &["--version"]) {
        return Some(line);
    }
    #[cfg(target_os = "windows")]
    for candidate in git_candidates() {
        if candidate.is_file()
            && let Some(line) = probe(&candidate.to_string_lossy(), &["--version"])
        {
            return Some(line);
        }
    }
    None
}

#[cfg(target_os = "windows")]
fn git_candidates() -> Vec<PathBuf> {
    let mut roots: Vec<PathBuf> = Vec::new();
    for key in ["ProgramFiles", "ProgramFiles(x86)"] {
        if let Some(root) = std::env::var_os(key) {
            roots.push(PathBuf::from(root));
        }
    }
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        let local = PathBuf::from(local);
        roots.push(local.join("Programs"));
        roots.push(local.join("Microsoft").join("WinGet").join("Links"));
    }
    let mut out = Vec::new();
    for root in roots {
        out.push(root.join("Git").join("cmd").join("git.exe"));
        out.push(root.join("Git").join("bin").join("git.exe"));
        out.push(root.join("git.exe"));
    }
    out
}

fn check_rust(winget: bool) -> DepItem {
    let installable = installable_for("rust", winget);
    if let Some(line) = probe("cargo", &["--version"]).or_else(|| probe("rustc", &["--version"])) {
        return item("rust", true, line, installable);
    }
    #[cfg(target_os = "windows")]
    if let Some(home) = std::env::var_os("USERPROFILE") {
        let bin = PathBuf::from(home).join(".cargo").join("bin");
        for exe in ["cargo.exe", "rustc.exe"] {
            let path = bin.join(exe);
            if path.is_file()
                && let Some(line) = probe(&path.to_string_lossy(), &["--version"])
            {
                return item("rust", true, line, installable);
            }
        }
    }
    item(
        "rust",
        false,
        missing_detail("rust", "Not found (no cargo or rustc)."),
        installable,
    )
}

fn check_vcredist(winget: bool) -> DepItem {
    let installable = installable_for("vcredist", winget);
    #[cfg(target_os = "windows")]
    {
        if vc_runtime_installed() {
            item(
                "vcredist",
                true,
                "Installed (vcruntime140.dll, msvcp140.dll)",
                installable,
            )
        } else {
            item(
                "vcredist",
                false,
                "Missing vcruntime140.dll / msvcp140.dll in System32",
                installable,
            )
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = installable;
        item("vcredist", true, "Not needed on this system", false)
    }
}

#[cfg(target_os = "windows")]
fn vc_runtime_installed() -> bool {
    let root = std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into());
    let system = PathBuf::from(root).join("System32");
    system.join("vcruntime140.dll").is_file() && system.join("msvcp140.dll").is_file()
}

fn check_dxc(winget: bool) -> DepItem {
    match find_dxc() {
        Some(path) => item(
            "dxc",
            true,
            path.display().to_string(),
            installable_for("dxc", winget),
        ),
        None => item(
            "dxc",
            false,
            missing_detail("dxc", "dxc.exe not found."),
            installable_for("dxc", winget),
        ),
    }
}

#[cfg(target_os = "windows")]
pub(crate) fn find_dxc() -> Option<PathBuf> {
    if let Some(named) = std::env::var_os("DXC") {
        let path = PathBuf::from(named);
        if path.is_file() {
            return Some(path);
        }
    }
    if let Some(paths) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&paths) {
            let candidate = dir.join("dxc.exe");
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    let mut kits: Vec<PathBuf> = Vec::new();
    for key in ["ProgramFiles(x86)", "ProgramFiles"] {
        if let Some(root) = std::env::var_os(key) {
            let bin = PathBuf::from(root)
                .join("Windows Kits")
                .join("10")
                .join("bin");
            if let Ok(entries) = fs::read_dir(&bin) {
                for entry in entries.flatten() {
                    let candidate = entry.path().join("x64").join("dxc.exe");
                    if candidate.is_file() {
                        kits.push(candidate);
                    }
                }
            }
        }
    }
    kits.sort();
    if let Some(newest) = kits.pop() {
        return Some(newest);
    }
    let local = vl_platform::app_local_root()
        .join("tools")
        .join("dxc")
        .join("dxc.exe");
    local.is_file().then_some(local)
}

#[cfg(not(target_os = "windows"))]
pub(crate) fn find_dxc() -> Option<PathBuf> {
    if let Some(named) = std::env::var_os("DXC") {
        let path = PathBuf::from(named);
        if path.is_file() {
            return Some(path);
        }
    }
    probe("dxc", &["--version"]).map(|_| PathBuf::from("dxc"))
}

#[cfg(target_os = "windows")]
fn missing_detail(_id: &str, reason: &str) -> String {
    reason.to_owned()
}

#[cfg(not(target_os = "windows"))]
fn missing_detail(id: &str, reason: &str) -> String {
    format!("{reason} {}", linux_hint(id))
}

#[cfg(not(target_os = "windows"))]
fn linux_hint(id: &str) -> &'static str {
    match id {
        "git" => {
            "Install Git with your package manager (sudo apt install git, sudo dnf install git, or sudo pacman -S git)."
        }
        "rust" => {
            "Install Rust with rustup (https://rustup.rs), or from your distro's rust/cargo package."
        }
        "vcredist" => {
            "The Visual C++ runtime is Windows-only; Linux builds use the system libraries."
        }
        "dxc" => {
            "Install the DirectX Shader Compiler from https://github.com/microsoft/DirectXShaderCompiler/releases or your distro's dxcompiler package."
        }
        _ => "Install it with your system package manager.",
    }
}

// ----------------------------------------------------------------------------------- install

/// One-click install for `id`, streaming the installer output through `progress`.
pub fn install(id: &str, progress: &Reporter) -> Result<String, String> {
    let id = id.trim().to_ascii_lowercase();
    if !IDS.contains(&id.as_str()) {
        return Err(format!("unknown dependency: {id}"));
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = progress;
        Err(format!(
            "{} is managed by your Linux distribution. {}",
            dep_name(&id),
            linux_hint(&id)
        ))
    }
    #[cfg(target_os = "windows")]
    {
        if let Some(current) = check().into_iter().find(|entry| entry.id == id)
            && current.ok
        {
            return Ok(format!(
                "{} is already installed ({}).",
                current.name, current.detail
            ));
        }
        match id.as_str() {
            "git" => install_git(progress),
            "rust" => install_rust(progress),
            "vcredist" => install_vcredist(progress),
            "dxc" => install_dxc(progress),
            _ => Err(format!("unknown dependency: {id}")),
        }
    }
}

fn winget_args(package: &str) -> Vec<String> {
    vec![
        "install".to_owned(),
        "--id".to_owned(),
        package.to_owned(),
        "-e".to_owned(),
        "--source".to_owned(),
        "winget".to_owned(),
        "--accept-package-agreements".to_owned(),
        "--accept-source-agreements".to_owned(),
        "--silent".to_owned(),
    ]
}

/// Picks the x64 Windows release zip from the DXC latest-release JSON.
fn dxc_asset(root: &Value) -> Option<(String, String, Option<String>)> {
    let items = root.get("assets")?.as_array()?;
    items
        .iter()
        .filter_map(|item| {
            let name = item.get("name")?.as_str()?.trim();
            let url = item.get("browser_download_url")?.as_str()?.trim();
            let lower = name.to_ascii_lowercase();
            if url.is_empty()
                || !lower.ends_with(".zip")
                || !lower.starts_with("dxc_")
                || lower.contains("linux")
                || lower.contains("arm")
                || lower.contains("osx")
                || lower.contains("macos")
            {
                return None;
            }
            let digest = item
                .get("digest")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|digest| !digest.is_empty())
                .map(str::to_owned);
            Some((name.to_owned(), url.to_owned(), digest))
        })
        .max_by(|left, right| left.0.cmp(&right.0))
}

#[cfg(target_os = "windows")]
fn run_streaming(mut command: Command, progress: &Reporter) -> Result<(i32, Vec<String>), String> {
    use std::io::{BufRead, BufReader};
    use std::os::windows::process::CommandExt;

    command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .creation_flags(0x0800_0000);
    let program = command.get_program().to_string_lossy().to_string();
    let mut child = command
        .spawn()
        .map_err(|error| format!("could not start {program}: {error}"))?;
    let mut handles = Vec::new();
    if let Some(stdout) = child.stdout.take() {
        let reporter = progress.clone();
        handles.push(std::thread::spawn(move || {
            let mut lines = Vec::new();
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                if !line.trim().is_empty() {
                    reporter.log(line.clone());
                    lines.push(line);
                }
            }
            lines
        }));
    }
    if let Some(stderr) = child.stderr.take() {
        let reporter = progress.clone();
        handles.push(std::thread::spawn(move || {
            let mut lines = Vec::new();
            for line in BufReader::new(stderr).lines().map_while(Result::ok) {
                if !line.trim().is_empty() {
                    reporter.log(line.clone());
                    lines.push(line);
                }
            }
            lines
        }));
    }
    let status = child
        .wait()
        .map_err(|error| format!("{program}: {error}"))?;
    let mut lines = Vec::new();
    for handle in handles {
        if let Ok(part) = handle.join() {
            lines.extend(part);
        }
    }
    Ok((status.code().unwrap_or(-1), lines))
}

#[cfg(target_os = "windows")]
fn download_with_progress(
    url: &str,
    dest: &std::path::Path,
    label: &str,
    progress: &Reporter,
) -> Result<(), String> {
    let mut last = -1_i64;
    progress.progress(Some(0.0), format!("Downloading {label}…"));
    crate::net::download_to_resume(url, dest, None, &mut |done, total| match total
        .filter(|total| *total > 0)
    {
        Some(total) => {
            let whole = ((done as f64 * 100.0 / total as f64).round() as i64).min(100);
            if whole != last {
                last = whole;
                progress.progress(
                    Some(whole as f64),
                    format!("Downloading {label} — {whole}%"),
                );
            }
        }
        None => progress.progress(None, format!("Downloading {label} — {done} bytes")),
    })
}

#[cfg(target_os = "windows")]
fn winget_install(package: &str, progress: &Reporter) -> Result<(), String> {
    if !has_winget() {
        return Err("winget is not available on this PC.".to_owned());
    }
    let args = winget_args(package);
    progress.progress(None, format!("Installing {package} with winget…"));
    progress.log(format!("winget {}", args.join(" ")));
    let mut command = Command::new("winget");
    command.args(&args);
    let (code, lines) = run_streaming(command, progress)?;
    if code == 0 {
        return Ok(());
    }
    // winget exits non-zero when the package is already there with no upgrade.
    let already = lines.iter().any(|line| {
        let lower = line.to_ascii_lowercase();
        lower.contains("already installed")
            || lower.contains("no newer package versions")
            || lower.contains("no applicable upgrade")
    });
    if already {
        return Ok(());
    }
    Err(format!("winget exited with code {code} for {package}."))
}

#[cfg(target_os = "windows")]
fn install_git(progress: &Reporter) -> Result<String, String> {
    winget_install("Git.Git", progress)?;
    if let Some(version) = find_git_version() {
        return Ok(format!("Git installed ({version})."));
    }
    Err(
        "Git was installed, but this running launcher cannot see it on PATH yet. Restart ViceLauncher and check again."
            .to_owned(),
    )
}

#[cfg(target_os = "windows")]
fn install_rust(progress: &Reporter) -> Result<String, String> {
    if has_winget() {
        progress.progress(None, "Installing rustup with winget…");
        if let Err(error) = winget_install("Rustlang.Rustup", progress) {
            progress.log(format!("winget could not install Rust: {error}"));
        }
    }
    if check_rust(true).ok {
        ensure_default_toolchain(progress)?;
        return Ok("Rust installed.".to_owned());
    }
    progress.progress(None, "Downloading rustup-init.exe…");
    install_rustup_direct(progress)?;
    if check_rust(true).ok {
        return Ok("Rust installed.".to_owned());
    }
    Err("Rust could not be installed automatically. Install it from https://rustup.rs, then check again.".to_owned())
}

#[cfg(target_os = "windows")]
fn cargo_bin(name: &str) -> Option<PathBuf> {
    std::env::var_os("USERPROFILE")
        .map(|home| PathBuf::from(home).join(".cargo").join("bin").join(name))
}

#[cfg(target_os = "windows")]
fn ensure_default_toolchain(progress: &Reporter) -> Result<(), String> {
    let rustup = if probe("rustup", &["--version"]).is_some() {
        "rustup".to_owned()
    } else if let Some(path) = cargo_bin("rustup.exe").filter(|path| path.is_file()) {
        path.to_string_lossy().into_owned()
    } else {
        return Ok(());
    };
    let listed = probe_all(&rustup, &["toolchain", "list"]).unwrap_or_default();
    if listed.to_ascii_lowercase().contains("stable") {
        return Ok(());
    }
    progress.log("Installing Rust's stable toolchain…");
    let mut command = Command::new(&rustup);
    command.args(["toolchain", "install", "stable", "--profile", "minimal"]);
    let (code, _) = run_streaming(command, progress)?;
    if code == 0 {
        Ok(())
    } else {
        Err(format!("rustup toolchain install exited with code {code}."))
    }
}

#[cfg(target_os = "windows")]
fn install_rustup_direct(progress: &Reporter) -> Result<(), String> {
    let dir = std::env::temp_dir().join("ViceLauncher-tools");
    fs::create_dir_all(&dir).map_err(|error| format!("{}: {error}", dir.display()))?;
    let exe = dir.join("rustup-init.exe");
    // The static URL is the same binary win.rustup.rs/x86_64 redirects to, and it publishes a
    // sibling .sha256 so the executable can be verified before it runs.
    let url = "https://static.rust-lang.org/rustup/dist/x86_64-pc-windows-msvc/rustup-init.exe";
    download_with_progress(url, &exe, "rustup-init.exe", progress)?;
    let published = crate::net::get_text(&format!("{url}.sha256"), None)?;
    let expected = published.split_whitespace().next().unwrap_or("");
    crate::updater::verify_sha256_file(&exe, expected).map_err(|_| {
        "The rustup download did not match its published SHA-256, so it was not run.".to_owned()
    })?;
    progress.log("rustup-init.exe matches its published SHA-256.");
    let mut command = Command::new(&exe);
    command
        .args([
            "-y",
            "--default-toolchain",
            "stable",
            "--profile",
            "minimal",
        ])
        .current_dir(&dir);
    let (code, _) = run_streaming(command, progress)?;
    if code == 0 {
        Ok(())
    } else {
        Err(format!("rustup-init exited with code {code}."))
    }
}

#[cfg(target_os = "windows")]
fn install_vcredist(progress: &Reporter) -> Result<String, String> {
    let dir = std::env::temp_dir().join("ViceLauncher-tools");
    fs::create_dir_all(&dir).map_err(|error| format!("{}: {error}", dir.display()))?;
    let exe = dir.join("vc_redist.x64.exe");
    // shortcut: Microsoft publishes no digest for this redirect and windows-sys has no WinVerifyTrust feature enabled, so the HTTPS delivery is the only integrity check; add an Authenticode check when that feature is available
    download_with_progress(
        "https://aka.ms/vs/17/release/vc_redist.x64.exe",
        &exe,
        "vc_redist.x64.exe",
        progress,
    )?;
    progress.progress(None, "Starting the Visual C++ installer…");
    let mut command = Command::new(&exe);
    command.args(["/install", "/quiet", "/norestart"]);
    let (code, _) = run_streaming(command, progress)?;
    let _ = fs::remove_file(&exe);
    if code == 3010 {
        return Ok(
            "Visual C++ runtime installed. Windows needs a restart before ports can use it."
                .to_owned(),
        );
    }
    if vc_runtime_installed() {
        return Ok("Visual C++ runtime installed.".to_owned());
    }
    if code == 0 {
        return Err(
            "The Visual C++ installer finished, but the runtime was not found afterwards."
                .to_owned(),
        );
    }
    Err(format!(
        "The Visual C++ installer exited with code {code}. If Windows asked for permission and refused it, run ViceLauncher as administrator and try again."
    ))
}

#[cfg(target_os = "windows")]
fn install_dxc(progress: &Reporter) -> Result<String, String> {
    progress.progress(None, "Finding the latest DirectX Shader Compiler release…");
    let root = crate::net::get_json(
        "https://api.github.com/repos/microsoft/DirectXShaderCompiler/releases/latest",
        None,
    )?;
    let (name, url, digest) = dxc_asset(&root).ok_or_else(|| {
        "The DirectX Shader Compiler release carried no Windows x64 zip.".to_owned()
    })?;
    let dir = std::env::temp_dir().join("ViceLauncher-tools");
    fs::create_dir_all(&dir).map_err(|error| format!("{}: {error}", dir.display()))?;
    let zip = dir.join(&name);
    download_with_progress(&url, &zip, &name, progress)?;
    if let Some(digest) = digest.as_deref()
        && let Err(error) = crate::updater::verify_digest(&zip, digest)
    {
        let _ = fs::remove_file(&zip);
        return Err(error);
    }
    progress.progress(None, "Extracting dxc.exe…");
    let folder = vl_platform::app_local_root().join("tools").join("dxc");
    if let Err(error) = extract_dxc(&zip, &folder) {
        let _ = fs::remove_file(&zip);
        return Err(error);
    }
    let _ = fs::remove_file(&zip);
    Ok(format!(
        "DirectX Shader Compiler installed to {}.",
        folder.display()
    ))
}

#[cfg(target_os = "windows")]
fn extract_dxc(zip_path: &std::path::Path, folder: &std::path::Path) -> Result<(), String> {
    let file =
        fs::File::open(zip_path).map_err(|error| format!("{}: {error}", zip_path.display()))?;
    let mut archive = zip::ZipArchive::new(file)
        .map_err(|error| format!("{}: not a zip: {error}", zip_path.display()))?;
    fs::create_dir_all(folder).map_err(|error| format!("{}: {error}", folder.display()))?;
    let wanted = ["dxc.exe", "dxcompiler.dll", "dxil.dll"];
    let mut found = [false; 3];
    for index in 0..archive.len() {
        let mut entry = archive
            .by_index(index)
            .map_err(|error| format!("{}: {error}", zip_path.display()))?;
        let name = entry.name().replace('\\', "/").to_ascii_lowercase();
        let Some(slot) = wanted
            .iter()
            .position(|want| name.ends_with(&format!("/x64/{want}")))
        else {
            continue;
        };
        let target = folder.join(wanted[slot]);
        let mut out =
            fs::File::create(&target).map_err(|error| format!("{}: {error}", target.display()))?;
        std::io::copy(&mut entry, &mut out)
            .map_err(|error| format!("{}: {error}", target.display()))?;
        found[slot] = true;
    }
    match found.iter().position(|ok| !ok) {
        Some(slot) => Err(format!(
            "The DirectX Shader Compiler zip did not carry bin/x64/{}.",
            wanted[slot]
        )),
        None => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn check_lists_the_four_dependencies() {
        let items = check();
        let ids: Vec<&str> = items.iter().map(|entry| entry.id.as_str()).collect();
        assert_eq!(ids, vec!["git", "rust", "vcredist", "dxc"]);
        for entry in &items {
            assert!(!entry.name.is_empty());
            assert!(!entry.detail.is_empty(), "{} has no detail", entry.id);
        }
        assert!(!can_install("nope"));
        assert!(!can_install(""));
    }

    #[test]
    fn winget_arguments_pin_the_package_and_stay_silent() {
        let args = winget_args("Git.Git");
        assert_eq!(args[0], "install");
        assert!(
            args.windows(2)
                .any(|pair| pair[0] == "--id" && pair[1] == "Git.Git")
        );
        assert!(
            args.windows(2)
                .any(|pair| pair[0] == "--source" && pair[1] == "winget")
        );
        for flag in [
            "-e",
            "--accept-package-agreements",
            "--accept-source-agreements",
            "--silent",
        ] {
            assert!(args.iter().any(|arg| arg == flag), "missing {flag}");
        }
    }

    #[test]
    fn dxc_asset_picks_the_windows_x64_zip() {
        let root: Value = serde_json::from_str(
            r#"{"assets":[
                {"name":"dxc_2026_11_26.zip","browser_download_url":"https://x/dxc.zip","digest":"sha256:abc"},
                {"name":"dxc_2026_11_26-linux.tar.gz","browser_download_url":"https://x/linux"},
                {"name":"dxc_2026_11_26_arm64.zip","browser_download_url":"https://x/arm"},
                {"name":"dxc_2026_10_01.zip","browser_download_url":"https://x/old.zip"}
            ]}"#,
        )
        .unwrap();
        let (name, url, digest) = dxc_asset(&root).unwrap();
        assert_eq!(name, "dxc_2026_11_26.zip");
        assert_eq!(url, "https://x/dxc.zip");
        assert_eq!(digest.as_deref(), Some("sha256:abc"));
        assert!(dxc_asset(&serde_json::json!({"assets": []})).is_none());
        assert!(dxc_asset(&serde_json::json!({})).is_none());
    }
}
