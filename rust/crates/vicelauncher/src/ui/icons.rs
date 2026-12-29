//! Embedded stroke icon set, tinted by GPUI's SVG alpha mask at paint time.

pub fn icon_bytes(path: &str) -> Option<&'static [u8]> {
    match path {
        "icons/search.svg" => Some(include_bytes!("../../assets/icons/search.svg")),
        "icons/palette.svg" => Some(include_bytes!("../../assets/icons/palette.svg")),
        "icons/eye.svg" => Some(include_bytes!("../../assets/icons/eye.svg")),
        "icons/chart.svg" => Some(include_bytes!("../../assets/icons/chart.svg")),
        "icons/sliders.svg" => Some(include_bytes!("../../assets/icons/sliders.svg")),
        "icons/gear.svg" => Some(include_bytes!("../../assets/icons/gear.svg")),
        "icons/home.svg" => Some(include_bytes!("../../assets/icons/home.svg")),
        "icons/cpu.svg" => Some(include_bytes!("../../assets/icons/cpu.svg")),
        "icons/play.svg" => Some(include_bytes!("../../assets/icons/play.svg")),
        "icons/download.svg" => Some(include_bytes!("../../assets/icons/download.svg")),
        "icons/mods.svg" => Some(include_bytes!("../../assets/icons/mods.svg")),
        "icons/save.svg" => Some(include_bytes!("../../assets/icons/save.svg")),
        "icons/folder.svg" => Some(include_bytes!("../../assets/icons/folder.svg")),
        "icons/pin.svg" => Some(include_bytes!("../../assets/icons/pin.svg")),
        "icons/wrench.svg" => Some(include_bytes!("../../assets/icons/wrench.svg")),
        "icons/star.svg" => Some(include_bytes!("../../assets/icons/star.svg")),
        "icons/trash.svg" => Some(include_bytes!("../../assets/icons/trash.svg")),
        "icons/plus.svg" => Some(include_bytes!("../../assets/icons/plus.svg")),
        "icons/lightbulb.svg" => Some(include_bytes!("../../assets/icons/lightbulb.svg")),
        "icons/refresh.svg" => Some(include_bytes!("../../assets/icons/refresh.svg")),
        "icons/arrow-left.svg" => Some(include_bytes!("../../assets/icons/arrow-left.svg")),
        "icons/arrow-up-right.svg" => Some(include_bytes!("../../assets/icons/arrow-up-right.svg")),
        "icons/chevron-right.svg" => Some(include_bytes!("../../assets/icons/chevron-right.svg")),
        "icons/chevron-down.svg" => Some(include_bytes!("../../assets/icons/chevron-down.svg")),
        "icons/stop.svg" => Some(include_bytes!("../../assets/icons/stop.svg")),
        "icons/monitor.svg" => Some(include_bytes!("../../assets/icons/monitor.svg")),
        "icons/alert.svg" => Some(include_bytes!("../../assets/icons/alert.svg")),
        "icons/check.svg" => Some(include_bytes!("../../assets/icons/check.svg")),
        "icons/github.svg" => Some(include_bytes!("../../assets/icons/github.svg")),
        "icons/ports.svg" => Some(include_bytes!("../../assets/icons/ports.svg")),
        "icons/controller.svg" => Some(include_bytes!("../../assets/icons/controller.svg")),
        "icons/package.svg" => Some(include_bytes!("../../assets/icons/package.svg")),
        "icons/win-minimize.svg" => Some(include_bytes!("../../assets/icons/win-minimize.svg")),
        "icons/win-maximize.svg" => Some(include_bytes!("../../assets/icons/win-maximize.svg")),
        "icons/win-restore.svg" => Some(include_bytes!("../../assets/icons/win-restore.svg")),
        "icons/win-close.svg" => Some(include_bytes!("../../assets/icons/win-close.svg")),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_shipped_icon_is_embedded_and_unknown_paths_miss() {
        for path in [
            "play",
            "download",
            "mods",
            "save",
            "folder",
            "pin",
            "wrench",
            "star",
            "trash",
            "plus",
            "lightbulb",
            "refresh",
            "arrow-left",
            "arrow-up-right",
            "chevron-right",
            "chevron-down",
            "search",
            "palette",
            "eye",
            "chart",
            "sliders",
            "gear",
            "home",
            "cpu",
            "stop",
            "monitor",
            "alert",
            "check",
            "github",
            "ports",
            "controller",
            "package",
            "win-minimize",
            "win-maximize",
            "win-restore",
            "win-close",
        ] {
            let key = format!("icons/{path}.svg");
            let bytes = icon_bytes(&key).unwrap_or_else(|| panic!("missing {key}"));
            assert!(bytes.starts_with(b"<svg"), "{key} is not an SVG");
        }
        assert!(icon_bytes("icons/missing.svg").is_none());
    }
}
