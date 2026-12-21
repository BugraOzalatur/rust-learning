//! Five-field cron expressions (`minute hour day-of-month month day-of-week`), evaluated in UTC.
//!
//! Supported per field: `*`, numbers, ranges `a-b`, steps `*/n` and `a-b/n`, lists `a,b-c`.
//! Day of week: 0–7, where both 0 and 7 are Sunday. As in classic cron, when *both* day fields
//! are restricted, a day matches if *either* matches (`0 0 13 * 5` = the 13th, and every Friday).
//! Names (`MON`, `JAN`) and `@daily`-style macros are not supported.

use thiserror::Error;

/// Parse errors.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum CronError {
    /// Not exactly five fields.
    #[error("expected 5 fields (minute hour day month weekday), found {0}")]
    FieldCount(usize),
    /// A field is malformed or out of range.
    #[error("invalid {field} field `{value}`")]
    Field {
        /// Field name.
        field: &'static str,
        /// Offending text.
        value: String,
    },
}

/// A parsed expression. Each field is a bitset of allowed values.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cron {
    minutes: u64,
    hours: u32,
    days: u32,
    months: u16,
    weekdays: u8,
    days_restricted: bool,
    weekdays_restricted: bool,
}

fn field(text: &str, name: &'static str, min: u32, max: u32) -> Result<(u64, bool), CronError> {
    let bad = || CronError::Field {
        field: name,
        value: text.to_owned(),
    };
    let num = |s: &str| {
        s.parse::<u32>()
            .ok()
            .filter(|n| (min..=max).contains(n))
            .ok_or_else(bad)
    };
    let mut bits = 0u64;
    for part in text.split(',') {
        let (range, step) = match part.split_once('/') {
            Some((r, s)) => (r, s.parse::<u32>().ok().filter(|&s| s > 0).ok_or_else(bad)?),
            None => (part, 1),
        };
        let (lo, hi) = match range {
            "*" => (min, max),
            r => match r.split_once('-') {
                Some((a, b)) => (num(a)?, num(b)?),
                None if step > 1 => (num(r)?, max), // `5/15` = from 5 to the end, every 15
                None => {
                    let n = num(r)?;
                    (n, n)
                }
            },
        };
        if lo > hi {
            return Err(bad());
        }
        let mut v = lo;
        while v <= hi {
            bits |= 1 << v;
            v += step;
        }
    }
    Ok((bits, text != "*"))
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "each bitset only has bits within its field's range"
)]
impl Cron {
    /// Parses an expression.
    ///
    /// # Errors
    /// [`CronError`] describing the first bad field.
    pub fn parse(expr: &str) -> Result<Self, CronError> {
        let f: Vec<&str> = expr.split_whitespace().collect();
        if f.len() != 5 {
            return Err(CronError::FieldCount(f.len()));
        }
        let (minutes, _) = field(f[0], "minute", 0, 59)?;
        let (hours, _) = field(f[1], "hour", 0, 23)?;
        let (days, days_restricted) = field(f[2], "day-of-month", 1, 31)?;
        let (months, _) = field(f[3], "month", 1, 12)?;
        let (mut weekdays, weekdays_restricted) = field(f[4], "day-of-week", 0, 7)?;
        if weekdays & (1 << 7) != 0 {
            weekdays = (weekdays | 1) & 0x7F; // 7 is Sunday too
        }
        Ok(Self {
            minutes,
            hours: hours as u32,
            days: days as u32,
            months: months as u16,
            weekdays: weekdays as u8,
            days_restricted,
            weekdays_restricted,
        })
    }

    fn day_matches(&self, day: u32, weekday: u32) -> bool {
        let dom = self.days & (1 << day) != 0;
        let dow = self.weekdays & (1 << weekday) != 0;
        match (self.days_restricted, self.weekdays_restricted) {
            (true, true) => dom || dow,
            (true, false) => dom,
            (false, true) => dow,
            (false, false) => true,
        }
    }

    /// The first matching minute strictly after `after` (Unix seconds, UTC), or `None` if nothing
    /// matches within 5 years (e.g. `0 0 30 2 *`). Cost: at most ~1 830 day checks plus 24 × 60
    /// bit tests on the matching day.
    #[must_use]
    pub fn next_after(&self, after: i64) -> Option<i64> {
        let start = after.div_euclid(60) * 60 + 60; // next whole minute
        let first_day = start.div_euclid(86_400);
        for day in first_day..first_day + 366 * 5 {
            let (_, month, dom) = civil_from_days(day);
            let weekday = (day + 4).rem_euclid(7) as u32; // 1970-01-01 was a Thursday (4)
            if self.months & (1 << month) == 0 || !self.day_matches(dom, weekday) {
                continue;
            }
            let day_start = day * 86_400;
            let from_minute = if day == first_day {
                (start - day_start) / 60
            } else {
                0
            };
            for minute_of_day in from_minute..24 * 60 {
                let (h, m) = (minute_of_day / 60, minute_of_day % 60);
                if self.hours & (1 << h) != 0 && self.minutes & (1 << m) != 0 {
                    return Some(day_start + minute_of_day * 60);
                }
            }
        }
        None
    }

    /// Whether the minute containing `t` matches.
    #[must_use]
    pub fn matches(&self, t: i64) -> bool {
        let day = t.div_euclid(86_400);
        let secs = t.rem_euclid(86_400);
        let (_, month, dom) = civil_from_days(day);
        let weekday = (day + 4).rem_euclid(7) as u32;
        self.months & (1 << month) != 0
            && self.day_matches(dom, weekday)
            && self.hours & (1 << (secs / 3600)) != 0
            && self.minutes & (1 << (secs / 60 % 60)) != 0
    }
}

/// Days since 1970-01-01 → (year, month 1–12, day 1–31). Howard Hinnant's `civil_from_days`.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "month and day are small and positive"
)]
fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (yoe + era * 400 + i64::from(m <= 2), m, d)
}

#[cfg(test)]
mod tests {
    use super::*;

    // Expected timestamps were computed with Python's `datetime` (UTC).
    const SUN_2026_12_13_1000: i64 = 1_797_156_000;

    #[test]
    fn next_fire_times() {
        let next = |e: &str, t: i64| Cron::parse(e).unwrap().next_after(t);
        assert_eq!(
            next("0 9 * * 1-5", SUN_2026_12_13_1000),
            Some(1_797_238_800),
            "Mon 2026-12-14 09:00"
        );
        assert_eq!(
            next("0 0 29 2 *", 1_767_225_600),
            Some(1_835_395_200),
            "leap day 2028-02-29"
        );
        assert_eq!(
            next("30 2 31 * *", 1_775_001_600),
            Some(1_780_194_600),
            "skips April (30 days): 2026-05-31 02:30"
        );
        assert_eq!(
            next("0 0 13 * 5", 1_797_120_000),
            Some(1_797_552_000),
            "13th OR Friday; start is exclusive: Fri 12-18"
        );
        assert_eq!(
            next("0 0 * * *", 1_797_206_370),
            Some(1_797_206_400),
            "30 s before midnight"
        );
        assert_eq!(next("0 0 30 2 *", 0), None, "February 30 never happens");
        assert_eq!(
            next("*/15 * * * *", 1_797_156_000 + 61),
            Some(1_797_156_000 + 900)
        );
        assert_eq!(
            next("0 0 * * 7", SUN_2026_12_13_1000),
            next("0 0 * * 0", SUN_2026_12_13_1000),
            "7 = Sunday"
        );
    }

    #[test]
    fn parse_errors() {
        assert_eq!(Cron::parse("* * * *"), Err(CronError::FieldCount(4)));
        for bad in [
            "60 * * * *",
            "* 24 * * *",
            "* * 0 * *",
            "* * * 13 *",
            "* * * * 8",
            "*/0 * * * *",
            "5-1 * * * *",
            "a * * * *",
            "1,,2 * * * *",
        ] {
            assert!(Cron::parse(bad).is_err(), "{bad} should be rejected");
        }
        assert!(Cron::parse("0,30 8-18/2 1-7 1,4,7,10 1-5").is_ok());
    }

    #[test]
    fn calendar_matches_known_dates() {
        assert_eq!(civil_from_days(0), (1970, 1, 1));
        assert_eq!(civil_from_days(1_835_395_200 / 86_400), (2028, 2, 29));
        assert_eq!(civil_from_days(-1), (1969, 12, 31));
    }
}
