//! The language this PC is set to.

/// Such as "de-DE" or "pt_BR.UTF-8"; empty when unknown.
#[cfg(target_os = "windows")]
#[allow(unsafe_code)]
pub fn locale() -> String {
    use windows_sys::Win32::Globalization::{GetUserDefaultUILanguage, LCIDToLocaleName};
    let mut name = [0u16; 85];
    // SAFETY: the buffer is live and its length is passed along.
    let written = unsafe {
        LCIDToLocaleName(
            u32::from(GetUserDefaultUILanguage()),
            name.as_mut_ptr(),
            name.len() as i32,
            0,
        )
    };
    // The count includes the closing zero.
    let length = usize::try_from(written).unwrap_or(0).saturating_sub(1);
    String::from_utf16_lossy(&name[..length])
}

/// A program opened from Finder gets no LANG, so a Mac is asked for its first language.
#[cfg(target_os = "macos")]
pub fn locale() -> String {
    std::process::Command::new("/usr/bin/defaults")
        .args(["read", "-g", "AppleLanguages"])
        .output()
        .ok()
        .and_then(|output| first_language(&String::from_utf8_lossy(&output.stdout)))
        .unwrap_or_else(from_environment)
}

/// The first entry of `( "de-DE", "en-US" )`.
#[cfg(any(target_os = "macos", test))]
fn first_language(list: &str) -> Option<String> {
    list.split(['(', ')', ',', '"', '\n'])
        .map(str::trim)
        .find(|part| !part.is_empty())
        .map(str::to_owned)
}

#[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
pub fn locale() -> String {
    from_environment()
}

#[cfg(not(target_os = "windows"))]
fn from_environment() -> String {
    ["LC_ALL", "LC_MESSAGES", "LANG"]
        .iter()
        .filter_map(|name| std::env::var(name).ok())
        .find(|value| !value.trim().is_empty())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_mac_names_its_first_language() {
        let first = super::first_language("(\n    \"pt-BR\",\n    \"en-US\"\n)\n");
        assert_eq!(first.as_deref(), Some("pt-BR"));
        // Without a region it comes unquoted.
        assert_eq!(super::first_language("(\n    de\n)").as_deref(), Some("de"));
        assert_eq!(super::first_language("(\n)\n"), None);
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn windows_names_its_language() {
        assert!(super::locale().contains('-'), "{}", super::locale());
    }
}
