//! Wall-clock time in the user's time zone, for times the UI shows as a
//! browser would (`toLocaleString`, `datetime-local`).

use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// A date and time without a zone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Civil {
    pub year: i64,
    pub month: u32,
    pub day: u32,
    pub hour: u32,
    pub minute: u32,
    pub second: u32,
    pub millis: u32,
}

fn seconds(at: SystemTime) -> (i64, u32) {
    match at.duration_since(UNIX_EPOCH) {
        Ok(d) => (d.as_secs() as i64, d.subsec_millis()),
        Err(e) => {
            let d = e.duration();
            let millis = d.subsec_millis();
            if millis == 0 {
                (-(d.as_secs() as i64), 0)
            } else {
                (-(d.as_secs() as i64) - 1, 1000 - millis)
            }
        }
    }
}

/// Seconds east of UTC in the local zone at `at` (0 where unknown).
pub fn local_offset(at: SystemTime) -> i64 {
    #[cfg(unix)]
    {
        let (secs, _) = seconds(at);
        let time = secs as libc::time_t;
        // SAFETY: `localtime_r` writes only into `tm`, which outlives the call.
        unsafe {
            let mut tm: libc::tm = std::mem::zeroed();
            if libc::localtime_r(&time, &mut tm).is_null() {
                return 0;
            }
            tm.tm_gmtoff as i64
        }
    }
    #[cfg(not(unix))]
    {
        let _ = at;
        0
    }
}

/// The IANA name of the local zone (as `moment.tz.guess()`), or `UTC±hh:mm`;
/// found once, as moment caches its guess, since finding it reads files.
pub fn zone_name() -> &'static str {
    static NAME: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    NAME.get_or_init(find_zone_name)
}

fn find_zone_name() -> String {
    if let Ok(tz) = std::env::var("TZ") {
        let tz = tz.trim_start_matches(':').trim();
        if tz.contains('/') && !tz.starts_with('/') {
            return tz.to_owned();
        }
    }
    #[cfg(unix)]
    {
        if let Ok(text) = std::fs::read_to_string("/etc/timezone") {
            let name = text.trim();
            if !name.is_empty() {
                return name.to_owned();
            }
        }
        if let Ok(target) = std::fs::read_link("/etc/localtime") {
            let text = target.to_string_lossy();
            if let Some((_, name)) = text.split_once("zoneinfo/") {
                return name.to_owned();
            }
        }
    }
    let offset = local_offset(SystemTime::now());
    if offset == 0 {
        return "UTC".into();
    }
    let sign = if offset < 0 { '-' } else { '+' };
    let abs = offset.abs();
    format!("UTC{sign}{:02}:{:02}", abs / 3600, abs % 3600 / 60)
}

/// `at` as a date and time `offset` seconds east of UTC.
pub fn civil(at: SystemTime, offset: i64) -> Civil {
    let (secs, millis) = seconds(at);
    let local = secs + offset;
    let days = local.div_euclid(86_400);
    let rest = local.rem_euclid(86_400);
    // Howard Hinnant's civil_from_days.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let year = yoe + era * 400 + i64::from(month <= 2);
    Civil {
        year,
        month,
        day,
        hour: (rest / 3_600) as u32,
        minute: (rest % 3_600 / 60) as u32,
        second: (rest % 60) as u32,
        millis,
    }
}

/// `at` in the local zone.
pub fn local(at: SystemTime) -> Civil {
    civil(at, local_offset(at))
}

/// The years a date may have: the Unix epoch's to the last four-digit
/// one, so every instant fits each platform's clock (Windows' cannot go
/// before 1601, where `SystemTime` arithmetic would panic).
pub const YEARS: std::ops::RangeInclusive<i64> = 1970..=9999;

/// 9999-12-31T23:59:59Z, the latest instant a cookie expiry is kept at.
pub const LAST_SECOND: u64 = 253_402_300_799;

fn days_from_civil(year: i64, month: u32, day: u32) -> Option<i64> {
    let year = year.checked_sub(i64::from(month <= 2))?;
    let era = year.div_euclid(400);
    let yoe = year.checked_sub(era.checked_mul(400)?)?;
    let mp = (i64::from(month) + 9) % 12;
    let doy = (153 * mp + 2) / 5 + i64::from(day) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era.checked_mul(146_097)?.checked_add(doe - 719_468)
}

/// The instant of a date and time `offset` seconds east of UTC; `None`
/// for a year outside [`YEARS`] or a time the clock cannot hold.
pub fn instant(c: &Civil, offset: i64) -> Option<SystemTime> {
    if !YEARS.contains(&c.year) {
        return None;
    }
    let secs = days_from_civil(c.year, c.month, c.day)?
        .checked_mul(86_400)?
        .checked_add(i64::from(c.hour) * 3_600 + i64::from(c.minute) * 60 + i64::from(c.second))?
        .checked_sub(offset)?;
    let at = if secs >= 0 {
        UNIX_EPOCH.checked_add(Duration::from_secs(secs.unsigned_abs()))?
    } else {
        UNIX_EPOCH.checked_sub(Duration::from_secs(secs.unsigned_abs()))?
    };
    at.checked_add(Duration::from_millis(u64::from(c.millis)))
}

/// A local date and time as the local instant (its offset taken at that
/// time); `None` as for [`instant`].
pub fn from_local(c: &Civil) -> Option<SystemTime> {
    let guess = instant(c, 0)?;
    let offset = local_offset(guess);
    let at = instant(c, offset)?;
    // Near a change of offset the first guess can be an hour off.
    let second = local_offset(at);
    if second == offset {
        Some(at)
    } else {
        instant(c, second)
    }
}

/// `now` plus `secs`, held at [`LAST_SECOND`] where it would pass it.
pub fn after(now: SystemTime, secs: u64) -> SystemTime {
    let last = UNIX_EPOCH + Duration::from_secs(LAST_SECOND);
    now.checked_add(Duration::from_secs(secs))
        .map_or(last, |at| at.min(last))
}

/// `YYYY-MM-DDTHH:MM`, a `datetime-local` value.
pub fn datetime_local(c: &Civil) -> String {
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}",
        c.year, c.month, c.day, c.hour, c.minute
    )
}

/// Parse `YYYY-MM-DDTHH:MM` (or with a space, or `:SS`); a year outside
/// [`YEARS`] is no value.
pub fn parse_datetime_local(text: &str) -> Option<Civil> {
    let text = text.trim();
    let (date, time) = text.split_once(['T', ' '])?;
    let mut d = date.split('-');
    let year: i64 = d.next()?.parse().ok()?;
    let month: u32 = d.next()?.parse().ok()?;
    let day: u32 = d.next()?.parse().ok()?;
    if d.next().is_some() || !YEARS.contains(&year) {
        return None;
    }
    let mut t = time.split(':');
    let hour: u32 = t.next()?.parse().ok()?;
    let minute: u32 = t.next()?.parse().ok()?;
    let second: u32 = match t.next() {
        Some(s) => s.parse().ok()?,
        None => 0,
    };
    let days_in_month = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if (year % 4 == 0 && year % 100 != 0) || year % 400 == 0 => 29,
        2 => 28,
        _ => return None,
    };
    if day == 0 || day > days_in_month || hour > 23 || minute > 59 || second > 59 {
        return None;
    }
    Some(Civil {
        year,
        month,
        day,
        hour,
        minute,
        second,
        millis: 0,
    })
}

/// `Date.toUTCString()`: `Wed, 21 Oct 2026 07:28:00 GMT`.
pub fn utc_string(at: SystemTime) -> String {
    const DAYS: [&str; 7] = ["Thu", "Fri", "Sat", "Sun", "Mon", "Tue", "Wed"];
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let c = civil(at, 0);
    let (secs, _) = seconds(at);
    let weekday = DAYS[secs.div_euclid(86_400).rem_euclid(7) as usize];
    format!(
        "{weekday}, {:02} {} {:04} {:02}:{:02}:{:02} GMT",
        c.day,
        MONTHS[(c.month - 1) as usize],
        c.year,
        c.hour,
        c.minute,
        c.second
    )
}

/// `toLocaleTimeString('en-US', { hour12: false, … fractionalSecondDigits: 3 })`.
pub fn time_millis(at: SystemTime) -> String {
    let c = local(at);
    format!(
        "{:02}:{:02}:{:02}.{:03}",
        c.hour, c.minute, c.second, c.millis
    )
}

/// `Date.toLocaleString()` in an en-US locale: `12/20/2026, 3:04:05 PM`.
pub fn locale_string(at: SystemTime) -> String {
    let c = local(at);
    let (hour, half) = match c.hour {
        0 => (12, "AM"),
        1..=11 => (c.hour, "AM"),
        12 => (12, "PM"),
        h => (h - 12, "PM"),
    };
    format!(
        "{}/{}/{}, {}:{:02}:{:02} {half}",
        c.month, c.day, c.year, hour, c.minute, c.second
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn civil_round_trips_and_formats() {
        let at = UNIX_EPOCH + Duration::from_millis(1_792_655_280_123);
        let c = civil(at, 0);
        assert_eq!(datetime_local(&c), "2026-10-22T07:48");
        assert_eq!(instant(&c, 0), Some(at));
        assert_eq!(utc_string(at), "Thu, 22 Oct 2026 07:48:00 GMT");
        let tokyo = civil(at, 9 * 3600);
        assert_eq!(datetime_local(&tokyo), "2026-10-22T16:48");
        assert_eq!(instant(&tokyo, 9 * 3600), Some(at));
        assert_eq!(utc_string(UNIX_EPOCH), "Thu, 01 Jan 1970 00:00:00 GMT");
    }

    #[test]
    fn datetime_local_values_parse_strictly() {
        let c = parse_datetime_local("2026-02-28T23:59").unwrap();
        assert_eq!(
            (c.year, c.month, c.day, c.hour, c.minute),
            (2026, 2, 28, 23, 59)
        );
        assert!(parse_datetime_local("2026-02-29T10:00").is_none());
        assert!(parse_datetime_local("2028-02-29 10:00:30").is_some());
        assert!(parse_datetime_local("2026-13-01T00:00").is_none());
        assert!(parse_datetime_local("soon").is_none());
        assert!(parse_datetime_local("").is_none());
    }

    #[test]
    fn out_of_range_years_are_refused_not_panics() {
        // Windows' FILETIME reaches back to 1601 and far past 9999.
        for text in ["1601-01-01T00:00", "1969-12-31T23:59", "30828-09-14T02:48"] {
            assert!(parse_datetime_local(text).is_none(), "{text}");
        }
        assert!(parse_datetime_local("9999-12-31T23:59").is_some());
        let far = Civil {
            year: i64::MAX,
            month: 1,
            day: 1,
            hour: 0,
            minute: 0,
            second: 0,
            millis: 0,
        };
        assert_eq!(instant(&far, 0), None);
        assert_eq!(
            instant(
                &Civil {
                    year: i64::MIN,
                    ..far
                },
                0
            ),
            None
        );
        assert_eq!(instant(&Civil { year: 1601, ..far }, 0), None);
        assert_eq!(
            from_local(&Civil {
                year: 10_000,
                ..far
            }),
            None
        );
        let last = Civil {
            year: 9999,
            month: 12,
            day: 31,
            hour: 23,
            minute: 59,
            second: 59,
            millis: 0,
        };
        assert_eq!(
            instant(&last, 0),
            Some(UNIX_EPOCH + Duration::from_secs(LAST_SECOND))
        );
        assert_eq!(instant(&last, i64::MIN), None);
    }

    #[test]
    fn after_saturates_at_the_last_second() {
        let last = UNIX_EPOCH + Duration::from_secs(LAST_SECOND);
        assert_eq!(after(UNIX_EPOCH, u64::MAX), last);
        assert_eq!(after(UNIX_EPOCH, 60), UNIX_EPOCH + Duration::from_secs(60));
    }

    #[test]
    fn the_zone_name_is_found_once() {
        let first = zone_name();
        assert!(!first.is_empty());
        assert!(std::ptr::eq(first, zone_name()));
    }
}
