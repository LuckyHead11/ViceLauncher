/// Built-in appearance themes, in menu order.
pub const THEME_IDS: [&str; 14] = [
    "dark",
    "light",
    "system",
    "nord",
    "tokyo",
    "catppuccin",
    "gruvbox",
    "rosepine",
    "dracula",
    "onedark",
    "monokai",
    "solarized",
    "everforest",
    "kanagawa",
];

/// Unknown saved theme names fall back to dark, like the current clients.
pub fn normalize_theme(pref: &str) -> &'static str {
    let cleaned: String = pref
        .trim()
        .to_lowercase()
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '-' && *c != '_')
        .collect();
    THEME_IDS
        .iter()
        .copied()
        .find(|id| *id == cleaned)
        .unwrap_or("dark")
}

/// Resolves a preference to the concrete palette to draw.
pub fn resolve_theme(pref: &str, system_dark: bool) -> &'static str {
    match normalize_theme(pref) {
        "system" => {
            if system_dark {
                "dark"
            } else {
                "light"
            }
        }
        other => other,
    }
}
