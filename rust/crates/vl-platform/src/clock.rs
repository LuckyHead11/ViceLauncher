//! The PC's own time zone. Files keep UTC; everything shown on screen goes through here.

/// Seconds to add to a UTC unix time to get this PC's wall clock at that moment.
#[cfg(target_os = "windows")]
#[allow(unsafe_code)]
pub fn local_offset_seconds(unix: i64) -> i64 {
    use windows_sys::Win32::Foundation::{FILETIME, SYSTEMTIME};
    use windows_sys::Win32::System::Time::{
        FileTimeToSystemTime, SystemTimeToFileTime, SystemTimeToTzSpecificLocalTime,
    };
    const EPOCH_DIFFERENCE: i64 = 11_644_473_600;
    let Some(ticks) = unix
        .checked_add(EPOCH_DIFFERENCE)
        .and_then(|seconds| seconds.checked_mul(10_000_000))
        .filter(|ticks| *ticks >= 0)
    else {
        return 0;
    };
    let utc_file = FILETIME {
        dwLowDateTime: ticks as u32,
        dwHighDateTime: (ticks >> 32) as u32,
    };
    let mut utc = SYSTEMTIME::default();
    let mut local = SYSTEMTIME::default();
    let mut local_file = FILETIME::default();
    // SAFETY: every pointer is to a live local; a null time zone means the PC's current one.
    let ok = unsafe {
        FileTimeToSystemTime(&utc_file, &mut utc) != 0
            && SystemTimeToTzSpecificLocalTime(std::ptr::null(), &utc, &mut local) != 0
            && SystemTimeToFileTime(&local, &mut local_file) != 0
    };
    if !ok {
        return 0;
    }
    let local_ticks =
        (i64::from(local_file.dwHighDateTime) << 32) | i64::from(local_file.dwLowDateTime);
    local_ticks / 10_000_000 - ticks / 10_000_000
}

#[cfg(unix)]
#[allow(unsafe_code)]
pub fn local_offset_seconds(unix: i64) -> i64 {
    let when = unix as libc::time_t;
    // SAFETY: tm is plain data and localtime_r only writes into it.
    unsafe {
        let mut tm: libc::tm = std::mem::zeroed();
        if libc::localtime_r(&when, &mut tm).is_null() {
            0
        } else {
            tm.tm_gmtoff
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn offset_is_a_real_time_zone() {
        for unix in [0, 1_700_000_000, 1_782_000_000] {
            let offset = super::local_offset_seconds(unix);
            assert!((-14 * 3600..=14 * 3600).contains(&offset), "{offset}");
            assert_eq!(offset % 60, 0);
        }
    }
}
