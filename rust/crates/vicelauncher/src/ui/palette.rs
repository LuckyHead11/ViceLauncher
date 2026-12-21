/// Palette for one concrete built-in appearance.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Palette {
    pub id: &'static str,
    pub name: &'static str,
    pub dark: bool,
    pub window: u32,
    pub panel: u32,
    pub panel2: u32,
    pub line: u32,
    pub text: u32,
    pub muted: u32,
    pub tab: u32,
    pub accent: u32,
    pub accent_text: u32,
    pub success: u32,
    pub success_text: u32,
    pub danger: u32,
    pub warn: u32,
    pub play_card: u32,
    pub chart_grid: u32,
    pub chart_pink: u32,
    pub tab_line: [u32; 4],
}

/// Appearance options in menu order, including the desktop-following System choice.
pub const THEME_OPTIONS: [(&str, &str); 14] = [
    ("dark", "Dark"),
    ("light", "Light"),
    ("system", "System"),
    ("nord", "Nord"),
    ("tokyo", "Tokyo Night"),
    ("catppuccin", "Catppuccin Mocha"),
    ("gruvbox", "Gruvbox Dark"),
    ("rosepine", "Rosé Pine Dawn"),
    ("dracula", "Dracula"),
    ("onedark", "One Dark"),
    ("monokai", "Monokai"),
    ("solarized", "Solarized Dark"),
    ("everforest", "Everforest"),
    ("kanagawa", "Kanagawa"),
];

/// Concrete palettes copied from `src/Theme/*.xaml`.
pub const PALETTES: [Palette; 13] = [
    Palette {
        id: "dark",
        name: "Dark",
        dark: true,
        window: 0x111316,
        panel: 0x171A1E,
        panel2: 0x1D2126,
        line: 0x2A2F36,
        text: 0xE6E8EA,
        muted: 0x9AA2AD,
        tab: 0xC4CBD5,
        accent: 0x9C86FF,
        accent_text: 0x111316,
        success: 0x4F9E6A,
        success_text: 0x111316,
        danger: 0xD2554A,
        warn: 0xC9A227,
        play_card: 0x14171B,
        chart_grid: 0x23282E,
        chart_pink: 0xF2508C,
        tab_line: [0x8468FF, 0xC64BEC, 0xFF4F8B, 0xFFBE66],
    },
    Palette {
        id: "light",
        name: "Light",
        dark: false,
        window: 0xF7F7F5,
        panel: 0xFFFFFF,
        panel2: 0xF0F0ED,
        line: 0xE2E2DD,
        text: 0x14161A,
        muted: 0x5F6672,
        tab: 0x3D444E,
        accent: 0x5B3FE0,
        accent_text: 0xFFFFFF,
        success: 0x276B43,
        success_text: 0xFFFFFF,
        danger: 0xB23B30,
        warn: 0x8A6A12,
        play_card: 0xFFFFFF,
        chart_grid: 0xE7E7E1,
        chart_pink: 0xC92A63,
        tab_line: [0x5B3FE0, 0xB03BD6, 0xE82E70, 0xD08A35],
    },
    Palette {
        id: "nord",
        name: "Nord",
        dark: true,
        window: 0x2E3440,
        panel: 0x3B4252,
        panel2: 0x434C5E,
        line: 0x4C566A,
        text: 0xECEFF4,
        muted: 0xA9B6C8,
        tab: 0xD8DEE9,
        accent: 0x88C0D0,
        accent_text: 0x1B2028,
        success: 0xA3BE8C,
        success_text: 0x1B2028,
        danger: 0xE79AA1,
        warn: 0xEBCB8B,
        play_card: 0x3B4252,
        chart_grid: 0x4C566A,
        chart_pink: 0xC9A5C3,
        tab_line: [0x81A1C1, 0x88C0D0, 0xC9A5C3, 0xEBCB8B],
    },
    Palette {
        id: "tokyo",
        name: "Tokyo Night",
        dark: true,
        window: 0x1A1B26,
        panel: 0x1F2335,
        panel2: 0x24283B,
        line: 0x3B4261,
        text: 0xC0CAF5,
        muted: 0x8F99C4,
        tab: 0xA9B1D6,
        accent: 0x7AA2F7,
        accent_text: 0x16161E,
        success: 0x9ECE6A,
        success_text: 0x15161E,
        danger: 0xF7768E,
        warn: 0xE0AF68,
        play_card: 0x1F2335,
        chart_grid: 0x3B4261,
        chart_pink: 0xBB9AF7,
        tab_line: [0x7AA2F7, 0xBB9AF7, 0xF7768E, 0xE0AF68],
    },
    Palette {
        id: "catppuccin",
        name: "Catppuccin Mocha",
        dark: true,
        window: 0x181825,
        panel: 0x1E1E2E,
        panel2: 0x313244,
        line: 0x45475A,
        text: 0xCDD6F4,
        muted: 0xA6ADC8,
        tab: 0xBAC2DE,
        accent: 0xCBA6F7,
        accent_text: 0x11111B,
        success: 0xA6E3A1,
        success_text: 0x11111B,
        danger: 0xF38BA8,
        warn: 0xF9E2AF,
        play_card: 0x1E1E2E,
        chart_grid: 0x45475A,
        chart_pink: 0xF5C2E7,
        tab_line: [0x89B4FA, 0xCBA6F7, 0xF38BA8, 0xFAB387],
    },
    Palette {
        id: "gruvbox",
        name: "Gruvbox Dark",
        dark: true,
        window: 0x282828,
        panel: 0x3C3836,
        panel2: 0x504945,
        line: 0x665C54,
        text: 0xEBDBB2,
        muted: 0xBDAE93,
        tab: 0xD5C4A1,
        accent: 0xFABD2F,
        accent_text: 0x282828,
        success: 0xB8BB26,
        success_text: 0x282828,
        danger: 0xFF7965,
        warn: 0xFABD2F,
        play_card: 0x3C3836,
        chart_grid: 0x665C54,
        chart_pink: 0xE3A2B4,
        tab_line: [0x93BBA8, 0xFABD2F, 0xFE8019, 0xE3A2B4],
    },
    Palette {
        id: "rosepine",
        name: "Rosé Pine Dawn",
        dark: false,
        window: 0xFAF4ED,
        panel: 0xFFFAF3,
        panel2: 0xF2E9E1,
        line: 0xD9CFC7,
        text: 0x3F3A57,
        muted: 0x6F6988,
        tab: 0x575279,
        accent: 0x7A6297,
        accent_text: 0xFFFFFF,
        success: 0x34765E,
        success_text: 0xFFFFFF,
        danger: 0xA94F68,
        warn: 0x966617,
        play_card: 0xFFFAF3,
        chart_grid: 0xD9CFC7,
        chart_pink: 0xA55369,
        tab_line: [0x6F5A8E, 0xB4637A, 0xD7827E, 0xBD8228],
    },
    Palette {
        id: "dracula",
        name: "Dracula",
        dark: true,
        window: 0x191A21,
        panel: 0x21222C,
        panel2: 0x343746,
        line: 0x44475A,
        text: 0xF8F8F2,
        muted: 0x9CA3B8,
        tab: 0xCCD0E0,
        accent: 0xBD93F9,
        accent_text: 0x191A21,
        success: 0x50FA7B,
        success_text: 0x191A21,
        danger: 0xFF5555,
        warn: 0xF1FA8C,
        play_card: 0x21222C,
        chart_grid: 0x3B3E4F,
        chart_pink: 0xFF79C6,
        tab_line: [0x8BE9FD, 0xBD93F9, 0xFF79C6, 0xF1FA8C],
    },
    Palette {
        id: "onedark",
        name: "One Dark",
        dark: true,
        window: 0x1E2127,
        panel: 0x282C34,
        panel2: 0x2C313A,
        line: 0x3E4451,
        text: 0xABB2BF,
        muted: 0x828997,
        tab: 0xC8CCD4,
        accent: 0x61AFEF,
        accent_text: 0x1E2127,
        success: 0x98C379,
        success_text: 0x1E2127,
        danger: 0xE06C75,
        warn: 0xE5C07B,
        play_card: 0x282C34,
        chart_grid: 0x3E4451,
        chart_pink: 0xC678DD,
        tab_line: [0x56B6C2, 0x61AFEF, 0xC678DD, 0xE5C07B],
    },
    Palette {
        id: "monokai",
        name: "Monokai",
        dark: true,
        window: 0x1E1F1C,
        panel: 0x272822,
        panel2: 0x34352E,
        line: 0x49483E,
        text: 0xF8F8F2,
        muted: 0xA6A28E,
        tab: 0xCFCFC2,
        accent: 0xA6E22E,
        accent_text: 0x1E1F1C,
        success: 0xA6E22E,
        success_text: 0x1E1F1C,
        danger: 0xF92672,
        warn: 0xE6DB74,
        play_card: 0x272822,
        chart_grid: 0x49483E,
        chart_pink: 0xF92672,
        tab_line: [0x66D9EF, 0xA6E22E, 0xFD971F, 0xF92672],
    },
    Palette {
        id: "solarized",
        name: "Solarized Dark",
        dark: true,
        window: 0x00212B,
        panel: 0x073642,
        panel2: 0x0A4350,
        line: 0x586E75,
        text: 0xEEE8D5,
        muted: 0x93A1A1,
        tab: 0xCBD5D3,
        accent: 0x268BD2,
        accent_text: 0x00212B,
        success: 0x859900,
        success_text: 0x00212B,
        danger: 0xDC322F,
        warn: 0xB58900,
        play_card: 0x073642,
        chart_grid: 0x586E75,
        chart_pink: 0xD33682,
        tab_line: [0x2AA198, 0x268BD2, 0x6C71C4, 0xB58900],
    },
    Palette {
        id: "everforest",
        name: "Everforest",
        dark: true,
        window: 0x1E2320,
        panel: 0x272E2A,
        panel2: 0x2F3833,
        line: 0x475258,
        text: 0xD3C6AA,
        muted: 0x9DA9A0,
        tab: 0xC5C0A7,
        accent: 0xA7C080,
        accent_text: 0x1E2320,
        success: 0xA7C080,
        success_text: 0x1E2320,
        danger: 0xE67E80,
        warn: 0xDBBC7F,
        play_card: 0x272E2A,
        chart_grid: 0x475258,
        chart_pink: 0xD699B6,
        tab_line: [0x83C092, 0xA7C080, 0xD699B6, 0xDBBC7F],
    },
    Palette {
        id: "kanagawa",
        name: "Kanagawa",
        dark: true,
        window: 0x16161D,
        panel: 0x1F1F28,
        panel2: 0x2A2A37,
        line: 0x363646,
        text: 0xDCD7BA,
        muted: 0x938AA9,
        tab: 0xC8C093,
        accent: 0x7E9CD8,
        accent_text: 0x16161D,
        success: 0x76946A,
        success_text: 0x16161D,
        danger: 0xC34043,
        warn: 0xE6C384,
        play_card: 0x1F1F28,
        chart_grid: 0x363646,
        chart_pink: 0xD27E99,
        tab_line: [0x7E9CD8, 0x957FB8, 0xD27E99, 0xE6C384],
    },
];

/// Resolves an appearance preference, including `system`, to its concrete palette.
pub fn palette(pref: &str, system_dark: bool) -> &'static Palette {
    let id = vl_core::theme::resolve_theme(pref, system_dark);
    PALETTES
        .iter()
        .find(|palette| palette.id == id)
        .unwrap_or(&PALETTES[0])
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::PathBuf;

    fn theme_file(name: &str) -> String {
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../../src/Theme")
            .join(name);
        fs::read_to_string(&path).unwrap_or_else(|err| panic!("{}: {err}", path.display()))
    }

    fn solid(xml: &str, key: &str) -> u32 {
        let needle = format!("x:Key=\"{key}\"");
        let start = xml.find(&needle).unwrap_or_else(|| panic!("missing {key}"));
        let end = xml[start..].find("/>").expect("solid brush should close") + start;
        let tag = &xml[start..end];
        let color = tag
            .find("Color=\"#")
            .unwrap_or_else(|| panic!("{key} has no Color"));
        let hex = &tag[color + "Color=\"#".len()..color + "Color=\"#".len() + 6];
        u32::from_str_radix(hex, 16).unwrap_or_else(|_| panic!("bad color {hex} for {key}"))
    }

    fn tab_stops(xml: &str) -> Vec<u32> {
        let start = xml.find("x:Key=\"TabLineBrush\"").expect("TabLineBrush");
        let end = xml[start..]
            .find("</LinearGradientBrush>")
            .expect("gradient close")
            + start;
        xml[start..end]
            .match_indices("Color=\"#")
            .map(|(offset, _)| {
                let hex = &xml
                    [start + offset + "Color=\"#".len()..start + offset + "Color=\"#".len() + 6];
                u32::from_str_radix(hex, 16).unwrap()
            })
            .collect()
    }

    #[test]
    fn concrete_palettes_have_reference_ids_names_and_bases() {
        let rows: Vec<(&str, &str, bool)> = PALETTES
            .iter()
            .map(|palette| (palette.id, palette.name, palette.dark))
            .collect();
        assert_eq!(
            rows,
            vec![
                ("dark", "Dark", true),
                ("light", "Light", false),
                ("nord", "Nord", true),
                ("tokyo", "Tokyo Night", true),
                ("catppuccin", "Catppuccin Mocha", true),
                ("gruvbox", "Gruvbox Dark", true),
                ("rosepine", "Rosé Pine Dawn", false),
                ("dracula", "Dracula", true),
                ("onedark", "One Dark", true),
                ("monokai", "Monokai", true),
                ("solarized", "Solarized Dark", true),
                ("everforest", "Everforest", true),
                ("kanagawa", "Kanagawa", true),
            ]
        );
        assert_eq!(THEME_OPTIONS.len(), 14);
        assert!(THEME_OPTIONS.contains(&("system", "System")));
        for (id, _) in THEME_OPTIONS {
            assert!(PALETTES.iter().any(|palette| palette.id == id) || id == "system");
        }
    }

    #[test]
    fn every_theme_option_previews_a_concrete_palette() {
        for (id, name) in THEME_OPTIONS {
            if id == "system" {
                assert_eq!(palette(id, true).id, "dark");
                assert_eq!(palette(id, false).id, "light");
            } else {
                assert_eq!(palette(id, true).id, id);
                assert_eq!(palette(id, false).id, id);
                assert_eq!(palette(id, true).name, name);
                assert_eq!(palette(id, false).name, name);
            }
        }
    }

    #[test]
    fn palette_resolution_handles_system_unknown_and_whitespace() {
        assert_eq!(palette("system", true).id, "dark");
        assert_eq!(palette("system", false).id, "light");
        assert_eq!(palette("nord", false).id, "nord");
        assert_eq!(palette("  Rose Pine  ", true).id, "rosepine");
        assert_eq!(palette("not-a-theme", false).id, "dark");
        for palette in &PALETTES {
            assert!(palette.tab_line.iter().all(|color| *color != 0));
        }
    }

    #[test]
    fn palettes_match_the_canonical_theme_xaml() {
        let files = [
            ("dark", "Dark.xaml"),
            ("light", "Light.xaml"),
            ("nord", "Nord.xaml"),
            ("tokyo", "TokyoNight.xaml"),
            ("catppuccin", "Catppuccin.xaml"),
            ("gruvbox", "Gruvbox.xaml"),
            ("rosepine", "RosePine.xaml"),
        ];
        for (id, file) in files {
            let xml = theme_file(file);
            let p = palette(id, true);
            assert_eq!(p.window, solid(&xml, "WindowBrush"), "{id} window");
            assert_eq!(p.panel, solid(&xml, "PanelBrush"), "{id} panel");
            assert_eq!(p.panel2, solid(&xml, "Panel2Brush"), "{id} panel2");
            assert_eq!(p.line, solid(&xml, "LineBrush"), "{id} line");
            assert_eq!(p.text, solid(&xml, "TextBrush"), "{id} text");
            assert_eq!(p.muted, solid(&xml, "MutedBrush"), "{id} muted");
            assert_eq!(p.tab, solid(&xml, "TabBrush"), "{id} tab");
            assert_eq!(p.accent, solid(&xml, "AccentBrush"), "{id} accent");
            assert_eq!(
                p.accent_text,
                solid(&xml, "AccentTextBrush"),
                "{id} accent text"
            );
            assert_eq!(p.success, solid(&xml, "SuccessBrush"), "{id} success");
            assert_eq!(
                p.success_text,
                solid(&xml, "SuccessTextBrush"),
                "{id} success text"
            );
            assert_eq!(p.danger, solid(&xml, "DangerBrush"), "{id} danger");
            assert_eq!(p.warn, solid(&xml, "WarnBrush"), "{id} warn");
            assert_eq!(p.play_card, solid(&xml, "PlayCardBrush"), "{id} play card");
            assert_eq!(
                p.chart_grid,
                solid(&xml, "ChartGridBrush"),
                "{id} chart grid"
            );
            assert_eq!(
                p.chart_pink,
                solid(&xml, "ChartPinkBrush"),
                "{id} chart pink"
            );
            assert_eq!(p.tab_line.to_vec(), tab_stops(&xml), "{id} tab line");
        }
    }

    fn linear_stops(xml: &str, key: &str) -> Vec<(u32, f32)> {
        let needle = format!("<LinearGradientBrush x:Key=\"{key}\"");
        let start = xml.find(&needle).unwrap_or_else(|| panic!("missing {key}"));
        let end = xml[start..]
            .find("</LinearGradientBrush>")
            .expect("gradient close")
            + start;
        xml[start..end]
            .split("<GradientStop ")
            .skip(1)
            .map(|part| {
                let c = part.find("Color=\"#").expect("stop color") + "Color=\"#".len();
                let color = u32::from_str_radix(&part[c..c + 6], 16).unwrap();
                let o = part.find("Offset=\"").expect("stop offset") + "Offset=\"".len();
                let tail = &part[o..];
                let quote = tail.find('"').expect("offset close");
                (color, tail[..quote].parse::<f32>().unwrap())
            })
            .collect()
    }

    #[test]
    fn extra_tokens_and_gradients_match_the_canonical_theme_xaml() {
        let files = [
            ("dark", "Dark.xaml"),
            ("light", "Light.xaml"),
            ("nord", "Nord.xaml"),
            ("tokyo", "TokyoNight.xaml"),
            ("catppuccin", "Catppuccin.xaml"),
            ("gruvbox", "Gruvbox.xaml"),
            ("rosepine", "RosePine.xaml"),
        ];
        for (id, file) in files {
            let xml = theme_file(file);
            let extra = crate::ui::palette_extra::extra(id);
            assert_eq!(extra.nvidia, solid(&xml, "NvidiaBrush"), "{id} nvidia");
            assert_eq!(extra.amd, solid(&xml, "AmdBrush"), "{id} amd");
            assert_eq!(extra.intel, solid(&xml, "IntelBrush"), "{id} intel");
            assert_eq!(extra.chart1, solid(&xml, "Chart1"), "{id} chart1");
            assert_eq!(extra.chart2, solid(&xml, "Chart2"), "{id} chart2");
            assert_eq!(extra.chart3, solid(&xml, "Chart3"), "{id} chart3");
            assert_eq!(extra.chart4, solid(&xml, "Chart4"), "{id} chart4");
            for (name, key, stored) in [
                ("outline", "OutlineBrush", extra.outline),
                ("progress", "ProgressBrush", extra.progress),
                ("tab_line", "TabLineBrush", extra.tab_line),
                ("session_accent", "SessionAccentBrush", extra.session_accent),
                ("launch_glow", "LaunchGlowBrush", extra.launch_glow),
                ("festive", "FestiveBrush", extra.festive),
                ("rail", "RailBrush", extra.rail),
            ] {
                assert_eq!(stored, linear_stops(&xml, key).as_slice(), "{id} {name}");
            }
        }
    }
}
