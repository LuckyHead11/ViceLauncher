//! Keeps small secrets unreadable in settings.json.
//!
//! On Windows the value is sealed with DPAPI (CryptProtectData) for the user who is logged in, so
//! a copy of settings.json does not hold the token as plain text. Other systems keep the value as
//! it is and `PROTECTS_AT_REST` is false there.

use std::sync::OnceLock;

/// Prefix of a protected value, so plain text from older builds stays readable.
pub const PREFIX: &str = "v1:";

/// True when this system protects secrets at rest (DPAPI on Windows).
pub const PROTECTS_AT_REST: bool = cfg!(windows);

/// Extra DPAPI entropy: the blob only opens for this launcher on this account.
const ENTROPY: &[u8] = b"ViceLauncher.GitHubToken.v1";

/// Seals `plain` for the current user. Returns the text to store, or None when this system
/// cannot protect it.
pub fn protect(plain: &str) -> Option<String> {
    protect_bytes(plain.as_bytes()).map(|sealed| format!("{PREFIX}{}", hex_encode(&sealed)))
}

/// Reads a stored value: protected (`v1:...`) or plain text. None when a sealed value cannot
/// be opened (another account, another PC, or a damaged copy).
pub fn unprotect(stored: &str) -> Option<String> {
    match stored.strip_prefix(PREFIX) {
        Some(sealed) => {
            let sealed = hex_decode(sealed)?;
            let plain = unprotect_bytes(&sealed)?;
            String::from_utf8(plain).ok()
        }
        None => Some(stored.to_owned()),
    }
}

/// True when `stored` is a protected value rather than plain text.
pub fn is_protected(stored: &str) -> bool {
    stored.starts_with(PREFIX)
}

fn hex_encode(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push(HEX[(byte >> 4) as usize] as char);
        out.push(HEX[(byte & 0x0f) as usize] as char);
    }
    out
}

fn hex_decode(text: &str) -> Option<Vec<u8>> {
    let raw = text.as_bytes();
    if !raw.len().is_multiple_of(2) {
        return None;
    }
    let digit = |byte: u8| -> Option<u8> {
        match byte {
            b'0'..=b'9' => Some(byte - b'0'),
            b'a'..=b'f' => Some(byte - b'a' + 10),
            b'A'..=b'F' => Some(byte - b'A' + 10),
            _ => None,
        }
    };
    let mut out = Vec::with_capacity(raw.len() / 2);
    for pair in raw.as_chunks::<2>().0 {
        out.push((digit(pair[0])? << 4) | digit(pair[1])?);
    }
    Some(out)
}

fn entropy() -> &'static [u8] {
    static SLOT: OnceLock<&'static [u8]> = OnceLock::new();
    SLOT.get_or_init(|| ENTROPY)
}

#[cfg(windows)]
fn protect_bytes(input: &[u8]) -> Option<Vec<u8>> {
    dpapi(true, input)
}

#[cfg(windows)]
fn unprotect_bytes(input: &[u8]) -> Option<Vec<u8>> {
    dpapi(false, input)
}

#[cfg(windows)]
#[allow(unsafe_code)]
fn dpapi(protect: bool, input: &[u8]) -> Option<Vec<u8>> {
    use std::ptr;
    use windows_sys::Win32::Foundation::{FALSE, LocalFree};
    use windows_sys::Win32::Security::Cryptography::{
        CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData,
    };

    let data = CRYPT_INTEGER_BLOB {
        cbData: u32::try_from(input.len()).ok()?,
        pbData: input.as_ptr() as *mut u8,
    };
    let entropy_bytes = entropy();
    let guard = CRYPT_INTEGER_BLOB {
        cbData: u32::try_from(entropy_bytes.len()).ok()?,
        pbData: entropy_bytes.as_ptr() as *mut u8,
    };
    let mut out = CRYPT_INTEGER_BLOB {
        cbData: 0,
        pbData: ptr::null_mut(),
    };
    // SAFETY: both blobs borrow valid slices for the call; `out` is freed below with LocalFree.
    let ok = unsafe {
        if protect {
            CryptProtectData(
                &data,
                ptr::null(),
                &guard,
                ptr::null(),
                ptr::null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out,
            )
        } else {
            CryptUnprotectData(
                &data,
                ptr::null_mut(),
                &guard,
                ptr::null(),
                ptr::null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out,
            )
        }
    };
    if ok == FALSE || out.pbData.is_null() {
        return None;
    }
    // SAFETY: DPAPI returned a LocalAlloc'd buffer of `cbData` bytes.
    let bytes = unsafe { std::slice::from_raw_parts(out.pbData, out.cbData as usize) }.to_vec();
    unsafe {
        LocalFree(out.pbData as *mut core::ffi::c_void);
    }
    Some(bytes)
}

#[cfg(not(windows))]
fn protect_bytes(_input: &[u8]) -> Option<Vec<u8>> {
    None
}

#[cfg(not(windows))]
fn unprotect_bytes(_input: &[u8]) -> Option<Vec<u8>> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_round_trips_and_rejects_junk() {
        let bytes = [0u8, 1, 15, 16, 127, 128, 255];
        let text = hex_encode(&bytes);
        assert_eq!(text, "00010f107f80ff");
        assert_eq!(hex_decode(&text).as_deref(), Some(&bytes[..]));
        assert_eq!(hex_decode("abc"), None);
        assert_eq!(hex_decode("zz"), None);
    }

    #[test]
    fn plain_text_from_older_builds_stays_readable() {
        assert!(!is_protected("ghp_example"));
        assert_eq!(unprotect("ghp_example").as_deref(), Some("ghp_example"));
        assert!(is_protected("v1:00"));
        // A damaged sealed value is not mistaken for the text after the prefix.
        assert_eq!(unprotect("v1:nothex"), None);
        assert_eq!(unprotect("v1:00112233"), None);
    }

    #[cfg(windows)]
    #[test]
    fn dpapi_round_trips_and_hides_the_text() {
        let token = "github_pat_11ABCDEFG_example-secret-value_0123456789";
        let sealed = protect(token).expect("DPAPI is available on Windows");
        assert!(sealed.starts_with(PREFIX), "{sealed}");
        assert!(!sealed.contains("github_pat_"), "{sealed}");
        assert!(!sealed.contains("example-secret"), "{sealed}");
        assert_eq!(unprotect(&sealed).as_deref(), Some(token));
        // Sealing twice gives different ciphertext (DPAPI salts each call).
        let again = protect(token).unwrap();
        assert_ne!(sealed, again);
        assert_eq!(unprotect(&again).as_deref(), Some(token));
    }

    #[cfg(windows)]
    #[test]
    fn damaged_or_foreign_blobs_do_not_open() {
        let token = format!("ghp_{}", "a".repeat(36));
        let sealed = protect(&token).unwrap();
        let hex = sealed.strip_prefix(PREFIX).unwrap();
        // Flip the last byte: the integrity check of DPAPI must reject it.
        let mut bytes = hex_decode(hex).unwrap();
        let last = bytes.len() - 1;
        bytes[last] ^= 0xff;
        let damaged = format!("{PREFIX}{}", hex_encode(&bytes));
        assert_eq!(unprotect(&damaged), None);
        // Random bytes are not a DPAPI blob.
        assert_eq!(
            unprotect(&format!("{PREFIX}{}", hex_encode(&[7u8; 32]))),
            None
        );
        // A blob without our extra entropy does not open either.
        assert_eq!(
            unprotect(&format!("{PREFIX}{}", hex_encode(b"plain"))),
            None
        );
    }
}
