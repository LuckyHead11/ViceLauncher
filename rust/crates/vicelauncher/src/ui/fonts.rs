//! Runtime UI font choice. WPF asks for "Segoe UI Variable Text, Segoe UI";
//! pick the same family when the host has it, then fall back down the list.

use std::sync::OnceLock;

static UI: OnceLock<String> = OnceLock::new();
static MONO: OnceLock<String> = OnceLock::new();

pub fn init(names: &[String]) {
    let has = |needle: &str| names.iter().any(|name| name.eq_ignore_ascii_case(needle));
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
