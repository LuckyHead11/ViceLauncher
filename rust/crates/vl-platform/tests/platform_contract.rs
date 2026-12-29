use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};
use vl_platform::{Capabilities, Os, capabilities, current_os, resolve_local_root};

fn temp_dir(tag: &str) -> PathBuf {
    let unique = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir =
        std::env::temp_dir().join(format!("vl-platform-{tag}-{}-{unique}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn portable_marker_selects_candidate_data_folder() {
    let root = temp_dir("portable");
    let portable = root.join("portable");
    let other = root.join("other");
    let home = root.join("home");
    fs::create_dir_all(&portable).unwrap();
    fs::create_dir_all(&other).unwrap();
    fs::write(portable.join("portable.txt"), "").unwrap();

    assert_eq!(
        resolve_local_root(&[portable.clone(), other], &home),
        portable.join("data")
    );
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn without_marker_uses_default_data_home() {
    let root = temp_dir("default");
    let candidate = root.join("candidate");
    let home = root.join("home");
    fs::create_dir_all(&candidate).unwrap();

    assert_eq!(
        resolve_local_root(&[candidate], &home),
        home.join("ViceLauncher")
    );
    assert_eq!(
        resolve_local_root(&[], Path::new("C:/Users/example/AppData/Local")),
        Path::new("C:/Users/example/AppData/Local").join("ViceLauncher")
    );
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn platform_capabilities_match_the_target_os() {
    #[cfg(target_os = "windows")]
    {
        assert_eq!(current_os(), Os::Windows);
        assert_eq!(
            capabilities(),
            Capabilities {
                os: Os::Windows,
                proton_launch: false,
                steam_shortcuts: false,
                xinput: true,
                appimage_update: false,
            }
        );
    }
    #[cfg(target_os = "macos")]
    {
        assert_eq!(current_os(), Os::MacOs);
        assert_eq!(
            capabilities(),
            Capabilities {
                os: Os::MacOs,
                proton_launch: false,
                steam_shortcuts: false,
                xinput: false,
                appimage_update: false,
            }
        );
    }
    #[cfg(target_os = "linux")]
    {
        assert_eq!(current_os(), Os::Linux);
        assert_eq!(
            capabilities(),
            Capabilities {
                os: Os::Linux,
                proton_launch: true,
                steam_shortcuts: true,
                xinput: false,
                appimage_update: true,
            }
        );
    }
}
