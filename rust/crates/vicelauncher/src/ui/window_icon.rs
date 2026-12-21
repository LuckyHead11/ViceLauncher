//! Taskbar/window icon helpers. Windows gets `src/app.ico` embedded by `build.rs`;
//! Linux passes a decoded PNG to X11 and keeps the installed icon in step with the
//! desktop entry (Wayland uses the app id).

use std::path::Path;
use std::sync::Arc;

use super::assets::resolve_asset_file;

pub const APP_ID: &str = "io.github.luckyhead11.ViceLauncher";

fn icon_name(festive: bool) -> &'static str {
    if festive {
        "logo-christmas.png"
    } else {
        "logo.png"
    }
}

/// Decodes the launcher PNG (`logo.png`, or the Santa-hat variant in season) for a window icon.
pub fn load_window_icon(assets_base: &Path, festive: bool) -> Option<Arc<image::RgbaImage>> {
    let file = resolve_asset_file(assets_base, icon_name(festive)).or_else(|| {
        assets_base
            .join(icon_name(festive))
            .is_file()
            .then(|| assets_base.join(icon_name(festive)))
    })?;
    let bytes = std::fs::read(file).ok()?;
    let decoded = image::load_from_memory(&bytes).ok()?.to_rgba8();
    Some(Arc::new(decoded))
}

/// Linux desktops match the Wayland app id to an icon named after it; keep that file
/// updated (including the Christmas variant) like the GTK client's `app_icon.py`.
#[cfg(target_os = "linux")]
pub fn sync_linux_icon(assets_base: &Path, festive: bool) {
    let name = icon_name(festive);
    let Some(source) = resolve_asset_file(assets_base, name).or_else(|| {
        let direct = assets_base.join(name);
        direct.is_file().then_some(direct)
    }) else {
        return;
    };
    let Ok(wanted) = std::fs::read(&source) else {
        return;
    };
    let data = std::env::var_os("XDG_DATA_HOME")
        .filter(|value| !value.is_empty())
        .map(std::path::PathBuf::from)
        .or_else(|| {
            std::env::var_os("HOME")
                .filter(|value| !value.is_empty())
                .map(|home| std::path::PathBuf::from(home).join(".local").join("share"))
        });
    let Some(data) = data else {
        return;
    };
    let icons = data
        .join("icons")
        .join("hicolor")
        .join("256x256")
        .join("apps");
    let target = icons.join(format!("{APP_ID}.png"));
    if std::fs::read(&target).ok().as_deref() == Some(wanted.as_slice()) {
        return;
    }
    if std::fs::create_dir_all(&icons).is_err() {
        return;
    }
    let tmp = icons.join(format!("{APP_ID}.png.tmp"));
    if std::fs::write(&tmp, &wanted).is_err() {
        return;
    }
    if std::fs::rename(&tmp, &target).is_err() {
        let _ = std::fs::remove_file(&tmp);
        return;
    }
    let cache = data.join("icons").join("hicolor");
    let _ = std::process::Command::new("gtk-update-icon-cache")
        .args(["-q", "-f", "-t"])
        .arg(cache)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn launcher_logos_decode_for_window_icons() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("..");
        let normal = load_window_icon(&root, false).expect("logo.png decodes");
        let festive = load_window_icon(&root, true).expect("logo-christmas.png decodes");
        assert_eq!(normal.dimensions(), (256, 256));
        assert_eq!(festive.dimensions(), (256, 256));
    }
}
