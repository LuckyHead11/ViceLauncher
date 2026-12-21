//! Generated radial glow overlays from `src/Theme/*.xaml` (stretch to the page bounds).

pub fn glow_bytes(path: &str) -> Option<&'static [u8]> {
    if let Some(rest) = path.strip_prefix("glow/")
        && let Some((theme, file)) = rest.split_once('/')
        && !matches!(
            theme,
            "dark" | "light" | "nord" | "tokyo" | "catppuccin" | "gruvbox" | "rosepine"
        )
    {
        let fallback = format!("glow/dark/{file}");
        return glow_bytes(&fallback);
    }
    match path {
        "glow/dark/sessions_glow.png" => {
            Some(include_bytes!("../../assets/glows/dark/sessions_glow.png"))
        }
        "glow/dark/sessions_glow_pink.png" => Some(include_bytes!(
            "../../assets/glows/dark/sessions_glow_pink.png"
        )),
        "glow/dark/play_violet.png" => {
            Some(include_bytes!("../../assets/glows/dark/play_violet.png"))
        }
        "glow/dark/play_pink.png" => Some(include_bytes!("../../assets/glows/dark/play_pink.png")),
        "glow/dark/play_amber.png" => {
            Some(include_bytes!("../../assets/glows/dark/play_amber.png"))
        }
        "glow/light/sessions_glow.png" => {
            Some(include_bytes!("../../assets/glows/light/sessions_glow.png"))
        }
        "glow/light/sessions_glow_pink.png" => Some(include_bytes!(
            "../../assets/glows/light/sessions_glow_pink.png"
        )),
        "glow/light/play_violet.png" => {
            Some(include_bytes!("../../assets/glows/light/play_violet.png"))
        }
        "glow/light/play_pink.png" => {
            Some(include_bytes!("../../assets/glows/light/play_pink.png"))
        }
        "glow/light/play_amber.png" => {
            Some(include_bytes!("../../assets/glows/light/play_amber.png"))
        }
        "glow/nord/sessions_glow.png" => {
            Some(include_bytes!("../../assets/glows/nord/sessions_glow.png"))
        }
        "glow/nord/sessions_glow_pink.png" => Some(include_bytes!(
            "../../assets/glows/nord/sessions_glow_pink.png"
        )),
        "glow/nord/play_violet.png" => {
            Some(include_bytes!("../../assets/glows/nord/play_violet.png"))
        }
        "glow/nord/play_pink.png" => Some(include_bytes!("../../assets/glows/nord/play_pink.png")),
        "glow/nord/play_amber.png" => {
            Some(include_bytes!("../../assets/glows/nord/play_amber.png"))
        }
        "glow/tokyo/sessions_glow.png" => {
            Some(include_bytes!("../../assets/glows/tokyo/sessions_glow.png"))
        }
        "glow/tokyo/sessions_glow_pink.png" => Some(include_bytes!(
            "../../assets/glows/tokyo/sessions_glow_pink.png"
        )),
        "glow/tokyo/play_violet.png" => {
            Some(include_bytes!("../../assets/glows/tokyo/play_violet.png"))
        }
        "glow/tokyo/play_pink.png" => {
            Some(include_bytes!("../../assets/glows/tokyo/play_pink.png"))
        }
        "glow/tokyo/play_amber.png" => {
            Some(include_bytes!("../../assets/glows/tokyo/play_amber.png"))
        }
        "glow/catppuccin/sessions_glow.png" => Some(include_bytes!(
            "../../assets/glows/catppuccin/sessions_glow.png"
        )),
        "glow/catppuccin/sessions_glow_pink.png" => Some(include_bytes!(
            "../../assets/glows/catppuccin/sessions_glow_pink.png"
        )),
        "glow/catppuccin/play_violet.png" => Some(include_bytes!(
            "../../assets/glows/catppuccin/play_violet.png"
        )),
        "glow/catppuccin/play_pink.png" => Some(include_bytes!(
            "../../assets/glows/catppuccin/play_pink.png"
        )),
        "glow/catppuccin/play_amber.png" => Some(include_bytes!(
            "../../assets/glows/catppuccin/play_amber.png"
        )),
        "glow/gruvbox/sessions_glow.png" => Some(include_bytes!(
            "../../assets/glows/gruvbox/sessions_glow.png"
        )),
        "glow/gruvbox/sessions_glow_pink.png" => Some(include_bytes!(
            "../../assets/glows/gruvbox/sessions_glow_pink.png"
        )),
        "glow/gruvbox/play_violet.png" => {
            Some(include_bytes!("../../assets/glows/gruvbox/play_violet.png"))
        }
        "glow/gruvbox/play_pink.png" => {
            Some(include_bytes!("../../assets/glows/gruvbox/play_pink.png"))
        }
        "glow/gruvbox/play_amber.png" => {
            Some(include_bytes!("../../assets/glows/gruvbox/play_amber.png"))
        }
        "glow/rosepine/sessions_glow.png" => Some(include_bytes!(
            "../../assets/glows/rosepine/sessions_glow.png"
        )),
        "glow/rosepine/sessions_glow_pink.png" => Some(include_bytes!(
            "../../assets/glows/rosepine/sessions_glow_pink.png"
        )),
        "glow/rosepine/play_violet.png" => Some(include_bytes!(
            "../../assets/glows/rosepine/play_violet.png"
        )),
        "glow/rosepine/play_pink.png" => {
            Some(include_bytes!("../../assets/glows/rosepine/play_pink.png"))
        }
        "glow/rosepine/play_amber.png" => {
            Some(include_bytes!("../../assets/glows/rosepine/play_amber.png"))
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_theme_has_five_embedded_png_glows() {
        for theme in [
            "dark",
            "light",
            "nord",
            "tokyo",
            "catppuccin",
            "gruvbox",
            "rosepine",
        ] {
            for glow in [
                "sessions_glow",
                "sessions_glow_pink",
                "play_violet",
                "play_pink",
                "play_amber",
            ] {
                let path = format!("glow/{theme}/{glow}.png");
                let bytes = glow_bytes(&path).unwrap_or_else(|| panic!("missing {path}"));
                assert_eq!(&bytes[..8], b"\x89PNG\r\n\x1a\n", "{path}");
            }
        }
        assert!(glow_bytes("glow/dark/missing.png").is_none());
    }
}
