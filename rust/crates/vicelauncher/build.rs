use std::env;
use std::fs;
use std::path::PathBuf;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    let manifest_dir = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").unwrap_or_default());
    let icon = manifest_dir
        .join("..")
        .join("..")
        .join("..")
        .join("src")
        .join("app.ico");
    println!("cargo:rerun-if-changed={}", icon.display());
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let out_dir = PathBuf::from(env::var_os("OUT_DIR").unwrap_or_default());
    let rc = out_dir.join("vicelauncher-icon.rc");
    let escaped = icon.display().to_string().replace('\\', "\\\\");
    // GPUI loads the window icon from resource id 1 of the executable (Windows).
    if fs::write(&rc, format!("1 ICON \"{escaped}\"\n")).is_ok() {
        let _ = embed_resource::compile(&rc, embed_resource::NONE).manifest_optional();
    }
}
