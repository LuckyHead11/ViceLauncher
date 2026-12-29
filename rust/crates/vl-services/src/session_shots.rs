//! Screenshots taken while a port runs (`SessionShots` + `SessionRecorder.Capture` in C#).

use std::path::{Path, PathBuf};
use vl_core::settings::Settings;

/// A very short interval must not fill the disk in a long session.
pub const SESSION_MAX: usize = 60;
/// Widths to choose from, in pixels; 0 keeps the picture as large as the game drew it.
pub const WIDTHS: [u32; 4] = [960, 1920, 2560, 0];
pub const WIDTH_SETTING: &str = "sessionShotWidth";

/// How wide screenshots are kept: wide enough to see the frame, small enough to keep and to share.
pub fn kept_width(settings: &Settings) -> u32 {
    u32::try_from(settings.integer(WIDTH_SETTING, i64::from(WIDTHS[0])))
        .ok()
        .filter(|width| WIDTHS.contains(width))
        .unwrap_or(WIDTHS[0])
}

/// Large pictures are kept as JPEG: as PNG a long session would fill gigabytes.
pub(crate) fn extension(width: u32) -> &'static str {
    if width == WIDTHS[0] { "png" } else { "jpg" }
}

/// A usable interval: 15 seconds to two hours, rounded to a hundredth of a minute.
pub fn interval_minutes(settings: &Settings) -> f64 {
    let minutes = settings.float("sessionShotMinutes", 12.0);
    if minutes.is_finite() && minutes > 0.0 {
        ((minutes * 100.0).round() / 100.0).clamp(0.25, 120.0)
    } else {
        12.0
    }
}

/// Where a report's screenshots live: beside the report itself.
pub fn folder(local_root: &Path, port_id: &str) -> PathBuf {
    local_root.join("sessions").join(port_id.trim())
}

/// The file behind one of a report's screenshot names. Only a plain file name is accepted, so an
/// edited report can never point the launcher, or a share, at some other file.
pub fn path(local_root: &Path, port_id: &str, name: &str) -> Option<PathBuf> {
    let name = name.trim();
    let plain = !name.is_empty() && name != "." && name != ".." && !name.contains(['/', '\\', ':']);
    plain
        .then(|| folder(local_root, port_id).join(name))
        .filter(|path| path.is_file())
}

/// Captures the running game into `target`, at most `width` pixels wide.
pub(crate) fn capture(pid: u32, target: &Path, width: u32) -> bool {
    if let Some(parent) = target.parent()
        && std::fs::create_dir_all(parent).is_err()
    {
        return false;
    }
    #[cfg(target_os = "windows")]
    {
        vl_platform::desktop::capture_game_window(pid)
            .and_then(|frame| image::RgbImage::from_raw(frame.width, frame.height, frame.rgb))
            .is_some_and(|full| save_small(full, target, width))
    }
    #[cfg(not(target_os = "windows"))]
    {
        // Wayland has no per-window capture without a prompt, so this is the whole screen.
        let _ = pid;
        let raw = target.with_extension("png");
        if !vl_platform::desktop::capture_screen_to(&raw) {
            return false;
        }
        let kept = image::open(&raw).is_ok_and(|full| save_small(full.into_rgb8(), target, width));
        if raw != target {
            let _ = std::fs::remove_file(&raw);
        }
        kept || raw == target
    }
}

fn shrink(full: image::RgbImage, most: u32) -> image::RgbImage {
    let (width, height) = full.dimensions();
    if most == 0 || width <= most {
        return full;
    }
    let scaled = (u64::from(height) * u64::from(most) / u64::from(width)).max(1) as u32;
    image::imageops::thumbnail(&full, most, scaled)
}

fn jpeg(picture: &image::RgbImage, quality: u8) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, quality)
        .encode_image(picture)
        .ok()
        .map(|()| out)
}

fn save_small(full: image::RgbImage, target: &Path, width: u32) -> bool {
    let small = shrink(full, width);
    if target.extension().is_some_and(|kind| kind == "jpg") {
        return jpeg(&small, 92).is_some_and(|bytes| std::fs::write(target, bytes).is_ok());
    }
    small
        .save_with_format(target, image::ImageFormat::Png)
        .is_ok()
}

/// A picture too large for the Vice Board, made small enough for it.
pub(crate) fn for_sharing(bytes: &[u8], most: usize) -> Option<Vec<u8>> {
    let small = shrink(image::load_from_memory(bytes).ok()?.into_rgb8(), 1920);
    [85, 60]
        .into_iter()
        .filter_map(|quality| jpeg(&small, quality))
        .find(|bytes| bytes.len() <= most)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn interval_is_clamped_and_falls_back() {
        let minutes = |raw: &str| {
            interval_minutes(
                &Settings::parse(&format!("{{\"sessionShotMinutes\":{raw}}}")).unwrap(),
            )
        };
        assert_eq!(minutes("0.1"), 0.25);
        assert_eq!(minutes("7"), 7.0);
        assert_eq!(minutes("999"), 120.0);
        assert_eq!(minutes("-1"), 12.0);
        assert_eq!(interval_minutes(&Settings::empty()), 12.0);
    }

    #[test]
    fn only_plain_names_inside_the_port_folder_resolve() {
        let root = std::env::temp_dir().join(format!("vl-shots-{}", std::process::id()));
        let dir = folder(&root, "vodka");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("a-1.png"), b"x").unwrap();
        std::fs::write(root.join("secret.png"), b"x").unwrap();
        assert_eq!(path(&root, "vodka", "a-1.png"), Some(dir.join("a-1.png")));
        assert_eq!(path(&root, "vodka", "../../secret.png"), None);
        assert_eq!(path(&root, "vodka", "missing.png"), None);
        let absolute = root.join("secret.png");
        assert_eq!(path(&root, "vodka", &absolute.to_string_lossy()), None);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn kept_screenshots_have_the_chosen_width() {
        let width = |raw: &str| {
            kept_width(&Settings::parse(&format!("{{\"{WIDTH_SETTING}\":{raw}}}")).unwrap())
        };
        assert_eq!(kept_width(&Settings::empty()), 960);
        assert_eq!(
            (width("0"), width("2560"), width("-1"), width("7")),
            (0, 2560, 960, 960)
        );
        for (most, size) in [
            (960, (960, 540)),
            (1920, (1920, 1080)),
            (2560, (2560, 1440)),
            (0, (3840, 2160)),
        ] {
            let target = std::env::temp_dir().join(format!(
                "vl-shot-{}-{most}.{}",
                std::process::id(),
                extension(most)
            ));
            assert!(save_small(image::RgbImage::new(3840, 2160), &target, most));
            assert_eq!(image::image_dimensions(&target).unwrap(), size);
            let shared = for_sharing(&std::fs::read(&target).unwrap(), 3_000_000).unwrap();
            let shared = image::load_from_memory(&shared).unwrap();
            assert_eq!(shared.width(), size.0.min(1920));
            let _ = std::fs::remove_file(&target);
        }
    }
}
