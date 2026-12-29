//! Runtime UI font choice. WPF asks for "Segoe UI Variable Text, Segoe UI";
//! pick the same family when the host has it, then fall back down the list.

use std::sync::OnceLock;

static UI: OnceLock<String> = OnceLock::new();
static MONO: OnceLock<String> = OnceLock::new();

pub fn init(names: &[String]) {
    let has = |needle: &str| names.iter().any(|name| name.eq_ignore_ascii_case(needle));
    // GPUI resolves a missing family through a fallback stack built at weight NORMAL, so on
    // Linux (no Segoe UI) every heavier weight silently renders regular. Pick a real installed
    // family here so weight selection stays inside the font family.
    #[cfg(target_os = "linux")]
    let ui = [
        "Segoe UI",
        "Liberation Sans",
        "DejaVu Sans",
        "Noto Sans",
        "Ubuntu",
        "Cantarell",
        "IBM Plex Sans",
        "Fira Sans",
        "Source Sans 3",
        "Source Sans Pro",
        "Open Sans",
        "Roboto",
        "Droid Sans",
        "FreeSans",
    ]
    .into_iter()
    .find(|family| has(family))
    .unwrap_or(".SystemUIFont");
    #[cfg(not(target_os = "linux"))]
    let ui = if has("Segoe UI Variable Text") {
        "Segoe UI Variable Text"
    } else if has("Segoe UI Variable") {
        "Segoe UI Variable"
    } else if has("Segoe UI") {
        "Segoe UI"
    } else {
        ".SystemUIFont"
    };
    let _ = UI.set(ui.to_owned());

    let mono = if has("Cascadia Mono") {
        "Cascadia Mono"
    } else if has("Consolas") {
        "Consolas"
    } else if has("DejaVu Sans Mono") {
        "DejaVu Sans Mono"
    } else if has("Liberation Mono") {
        "Liberation Mono"
    } else if has("Menlo") {
        "Menlo"
    } else {
        "monospace"
    };
    let _ = MONO.set(mono.to_owned());
}

pub fn ui() -> &'static str {
    UI.get().map(String::as_str).unwrap_or("Segoe UI")
}

pub fn mono() -> &'static str {
    MONO.get().map(String::as_str).unwrap_or("Cascadia Mono")
}
