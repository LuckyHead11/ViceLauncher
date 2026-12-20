//! Seasonal winter decorations: the same window as the WPF `FestiveOverlay`.

use vl_core::settings::Settings;

/// November 15 through January 1 inclusive (local calendar date).
pub fn season_active(month: u32, day: u32) -> bool {
    (month == 11 && day >= 15) || month == 12 || (month == 1 && day == 1)
}

pub fn active(settings: &Settings) -> bool {
    if !settings.christmas_decorations() {
        return false;
    }
    let (month, day) = local_date();
    season_active(month, day)
}

/// Local calendar month and day for the machine's timezone.
#[allow(unsafe_code)]
pub fn local_date() -> (u32, u32) {
    #[cfg(target_os = "windows")]
    {
        use windows_sys::Win32::Foundation::SYSTEMTIME;
        use windows_sys::Win32::System::SystemInformation::GetLocalTime;
        let mut time = SYSTEMTIME {
            wYear: 0,
            wMonth: 0,
            wDayOfWeek: 0,
            wDay: 0,
            wHour: 0,
            wMinute: 0,
            wSecond: 0,
            wMilliseconds: 0,
        };
        // SAFETY: GetLocalTime writes into a valid SYSTEMTIME on the stack.
        unsafe { GetLocalTime(&mut time) };
        (time.wMonth as u32, time.wDay as u32)
    }
    #[cfg(target_os = "linux")]
    {
        // SAFETY: time/localtime_r only read the initialized time_t and write into tm.
        unsafe {
            let mut now: libc::time_t = 0;
            libc::time(&mut now);
            let mut tm: libc::tm = std::mem::zeroed();
            if !libc::localtime_r(&now, &mut tm).is_null() {
                return ((tm.tm_mon + 1) as u32, tm.tm_mday as u32);
            }
        }
        utc_date()
    }
    #[cfg(not(any(target_os = "windows", target_os = "linux")))]
    {
        utc_date()
    }
}

#[cfg(not(target_os = "windows"))]
fn utc_date() -> (u32, u32) {
    let seconds = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|span| span.as_secs() as i64)
        .unwrap_or(0);
    let days = seconds.div_euclid(86400);
    let z = days + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = mp + if mp < 10 { 3 } else { -9 };
    (month as u32, day as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn season_matches_the_wpf_window() {
        assert!(!season_active(11, 14));
        assert!(season_active(11, 15));
        assert!(season_active(12, 1));
        assert!(season_active(12, 31));
        assert!(season_active(1, 1));
        assert!(!season_active(1, 2));
        assert!(!season_active(10, 31));
        assert!(!season_active(2, 1));
    }

    #[test]
    fn setting_can_turn_decorations_off() {
        let on = Settings::parse(r#"{"christmasDecorations":true}"#).unwrap();
        let off = Settings::parse(r#"{"christmasDecorations":false}"#).unwrap();
        let (month, day) = local_date();
        let season = season_active(month, day);
        assert_eq!(active(&on), season);
        assert!(!active(&off));
        let default = Settings::empty();
        assert_eq!(active(&default), season);
    }
}
