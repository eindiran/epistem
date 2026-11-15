//! Calendar dates for the `observed` and `expires` fields of a stem and the `assessed`
//! field of a record.

use jiff::civil::Date;
use jiff::{ToSpan, Zoned};

use crate::error::Error;

/// Environment variable holding an ISO date to use as today, so that expiry gives the
/// same answer on any day. Used by the tests.
pub(crate) const TODAY_ENV: &str = "EPISTEM_TODAY";

/// Parses a date written as `YYYY-MM-DD`. Other ISO 8601 forms are rejected so that every
/// record spells a date the same way.
pub(crate) fn parse(text: &str) -> Option<Date> {
    let bytes = text.as_bytes();
    let well_formed = bytes.len() == 10
        && bytes
            .iter()
            .enumerate()
            .all(|(position, byte)| match position {
                4 | 7 => *byte == b'-',
                _ => byte.is_ascii_digit(),
            });
    if !well_formed {
        return None;
    }
    let year = text[0..4].parse().ok()?;
    let month = text[5..7].parse().ok()?;
    let day = text[8..10].parse().ok()?;
    Date::new(year, month, day).ok()
}

/// Today's date in the local time zone, or the date in [`TODAY_ENV`] when it is set.
pub(crate) fn today() -> Result<Date, Error> {
    match std::env::var(TODAY_ENV) {
        Ok(text) => parse(&text).ok_or_else(|| {
            Error::Invalid(format!(
                "{TODAY_ENV} is `{text}`, expected a date in YYYY-MM-DD form"
            ))
        }),
        Err(_) => Ok(Zoned::now().date()),
    }
}

/// The date `days` after `start`, or `None` past the end of the supported calendar.
pub(crate) fn days_after(start: Date, days: i32) -> Option<Date> {
    start.checked_add(days.days()).ok()
}

/// The number of days from `start` to `end`, negative when `end` is earlier.
pub(crate) fn days_between(start: Date, end: Date) -> Option<i32> {
    start.until(end).ok().map(|span| span.get_days())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_only_padded_iso_dates() {
        assert_eq!(parse("2026-11-14"), Some(Date::constant(2026, 11, 14)));
        for rejected in [
            "2026-11-4",
            "20261114",
            "2026-11-14T00:00",
            "2026/11/14",
            " 2026-11-14",
            "",
        ] {
            assert_eq!(parse(rejected), None, "{rejected:?}");
        }
    }

    #[test]
    fn rejects_dates_that_are_not_on_the_calendar() {
        assert_eq!(parse("2026-02-29"), None);
        assert_eq!(parse("2028-02-29"), Some(Date::constant(2028, 2, 29)));
        assert_eq!(parse("2026-13-01"), None);
    }

    #[test]
    fn adds_days_across_a_year_boundary() {
        let start = Date::constant(2026, 12, 15);
        assert_eq!(days_after(start, 30), Some(Date::constant(2027, 1, 14)));
    }
}
