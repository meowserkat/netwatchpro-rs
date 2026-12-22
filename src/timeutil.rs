//! Wall-clock helpers without a date/time crate.  On Windows local time comes from the
//! OS time-zone rules; elsewhere (dev/test builds) UTC is used.

use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::OnceLock;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Dt { pub y: i32, pub mo: u32, pub d: u32, pub h: u32, pub mi: u32, pub s: u32 }

impl Dt {
    pub fn ymd(&self) -> String { format!("{:04}-{:02}-{:02}", self.y, self.mo, self.d) }
    pub fn full(&self) -> String { format!("{:04}-{:02}-{:02} {:02}:{:02}:{:02}", self.y, self.mo, self.d, self.h, self.mi, self.s) }
    pub fn hms(&self) -> String { format!("{:02}:{:02}:{:02}", self.h, self.mi, self.s) }
    pub fn stamp(&self) -> String { format!("{:04}{:02}{:02}_{:02}{:02}{:02}", self.y, self.mo, self.d, self.h, self.mi, self.s) }
}

fn wall() -> f64 { SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0) }

/// Seconds on a clock that only moves forward: starts at the wall-clock time and is unaffected
/// when Windows corrects the PC's clock.  Timeouts and durations use this, so a time sync can't
/// fake a GPS outage, hide a real one, or distort an outage length.  Use `to_unix` to display it.
pub fn now() -> f64 {
    static START: OnceLock<(Instant, f64)> = OnceLock::new();
    let (i, w) = START.get_or_init(|| (Instant::now(), wall()));
    w + i.elapsed().as_secs_f64()
}

/// Convert a `now()` value to unix seconds on the PC's current clock.
pub fn to_unix(t: f64) -> i64 {
    // Only follow real clock changes; tiny drift would make displayed times flicker by a second.
    static SHIFT: AtomicI64 = AtomicI64::new(0);
    let real = wall() - now();
    if (real - SHIFT.load(Ordering::Relaxed) as f64).abs() >= 2.0 { SHIFT.store(real.round() as i64, Ordering::Relaxed); }
    t as i64 + SHIFT.load(Ordering::Relaxed)
}

/// Days since 1970-01-01 -> (year, month, day).  (Howard Hinnant's algorithm.)
pub fn civil_from_days(z: i64) -> (i32, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    ((y + if m <= 2 { 1 } else { 0 }) as i32, m, d)
}

pub fn utc_from_unix(secs: i64) -> Dt {
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    let (y, mo, d) = civil_from_days(days);
    Dt { y, mo, d, h: (rem / 3600) as u32, mi: ((rem % 3600) / 60) as u32, s: (rem % 60) as u32 }
}

#[cfg(any(windows, nwp_check))]
pub fn local_from_unix(secs: i64) -> Dt {
    use crate::win32::*;
    // unix seconds -> FILETIME (100 ns ticks since 1601) -> UTC SYSTEMTIME -> local SYSTEMTIME
    let ticks = (secs as i128 * 10_000_000 + 116_444_736_000_000_000i128).max(0) as u64;
    let ft = FILETIME { dwLowDateTime: ticks as u32, dwHighDateTime: (ticks >> 32) as u32 };
    let mut utc = SYSTEMTIME::default();
    let mut loc = SYSTEMTIME::default();
    unsafe {
        if FileTimeToSystemTime(&ft, &mut utc) != 0
            && SystemTimeToTzSpecificLocalTime(std::ptr::null(), &utc, &mut loc) != 0
        {
            return Dt { y: loc.wYear as i32, mo: loc.wMonth as u32, d: loc.wDay as u32,
                        h: loc.wHour as u32, mi: loc.wMinute as u32, s: loc.wSecond as u32 };
        }
    }
    utc_from_unix(secs)
}

#[cfg(not(any(windows, nwp_check)))]
pub fn local_from_unix(secs: i64) -> Dt { utc_from_unix(secs) }

pub fn local_now() -> Dt { local_from_unix(wall() as i64) }
/// Format a `now()` value as local date and time.
pub fn fmt_ts(t: f64) -> String { local_from_unix(to_unix(t)).full() }

pub fn fmt_dur(sec: f64) -> String {
    let sec = sec.max(0.0) as u64;
    let (h, r) = (sec / 3600, sec % 3600);
    let (m, s) = (r / 60, r % 60);
    if h > 0 { format!("{}h {}m {}s", h, m, s) } else if m > 0 { format!("{}m {}s", m, s) } else { format!("{}s", s) }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn civil() {
        assert_eq!(utc_from_unix(0).full(), "1970-01-01 00:00:00");
        assert_eq!(utc_from_unix(1_700_000_000).full(), "2023-11-14 22:13:20");
        assert_eq!(utc_from_unix(951_782_400).full(), "2000-02-29 00:00:00");
    }
    #[test]
    fn clock_only_moves_forward() {
        let a = now();
        assert!(now() >= a);
        assert!((to_unix(a) - wall() as i64).abs() <= 1);
    }
    #[test]
    fn dur() {
        assert_eq!(fmt_dur(5.0), "5s");
        assert_eq!(fmt_dur(65.0), "1m 5s");
        assert_eq!(fmt_dur(3725.0), "1h 2m 5s");
    }
}
