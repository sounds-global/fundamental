//! [`server_spelling`]: a literal as TypeDB prints the value it reads from it.

use std::str::FromStr;

use chrono::{FixedOffset, NaiveDate, NaiveDateTime, NaiveTime};
use chrono_tz::TZ_VARIANTS;
use typeql::value::{
    DateFragment, DateTimeTZLiteral, DurationLiteral, DurationTime, IntegerLiteral, Sign,
    SignedDecimalLiteral, SignedDoubleLiteral, SignedIntegerLiteral, TimeFragment, TimeZone,
    ValueLiteral,
};

/// How TypeDB prints a date and time: always nine fractional digits.
const STAMP: &str = "%FT%T%.9f";
/// The fractional digits a decimal holds.
const DECIMAL_DIGITS: usize = 19;
const NANOS_PER_SECOND: u64 = 1_000_000_000;
const NANOS_PER_MINUTE: u64 = 60 * NANOS_PER_SECOND;
const NANOS_PER_HOUR: u64 = 60 * NANOS_PER_MINUTE;
/// The months of the years TypeDB's calendar spans: a longer duration is refused.
const MAX_MONTHS: u32 = 524_286 * 12;

/// The one spelling TypeDB 3.15 prints for the value it reads from `literal`, so that every
/// spelling of one value compares equal: `1e3` is `1000.0`, `PT90S` is `PT1M30S`, and
/// `2024-01-02T03:04Z` is `2024-01-02T03:04:00.000000000+00:00`.
///
/// Each value is read as the server reads it (`ir/translation/literal.rs`) and printed as
/// it prints it (`encoding/value`), with the same `chrono` calls for dates and times. The
/// value keeps the kind its literal has: `1` on a `double` is printed `1`, not `1.0`.
///
/// `None` for a string, which a [`Dialect`](super::dialect::Dialect) reads, and for a
/// literal the server refuses (a date that does not exist, a decimal of more than nineteen
/// fractional digits, an offset without minutes) or reads as another value than it says (a
/// duration finer than a nanosecond).
pub(crate) fn server_spelling(literal: &ValueLiteral) -> Option<String> {
    match literal {
        ValueLiteral::Boolean(boolean) => Some(boolean.value.clone()),
        ValueLiteral::Integer(integer) => integer_of(integer),
        ValueLiteral::Decimal(decimal) => decimal_of(decimal),
        ValueLiteral::Double(double) => double_of(double),
        ValueLiteral::Date(date) => date_of(&date.date).map(|date| date.to_string()),
        ValueLiteral::DateTime(datetime) => {
            let local = local_of(&datetime.date, &datetime.time)?;
            Some(local.format(STAMP).to_string())
        }
        ValueLiteral::DateTimeTz(datetime) => zoned_of(datetime),
        ValueLiteral::Duration(duration) => duration_of(duration),
        ValueLiteral::String(_) | ValueLiteral::Struct(_) => None,
    }
}

const fn negative(sign: Option<Sign>) -> bool {
    matches!(sign, Some(Sign::Minus))
}

fn integer_of(literal: &SignedIntegerLiteral) -> Option<String> {
    // Through an `i128`, as the server does: the digits of `i64::MIN` are no `i64`.
    let unsigned: i128 = literal.integral.parse().ok()?;
    let signed = if negative(literal.sign) {
        -unsigned
    } else {
        unsigned
    };
    i64::try_from(signed).ok().map(|whole| whole.to_string())
}

fn double_of(literal: &SignedDoubleLiteral) -> Option<String> {
    let unsigned: f64 = literal.double.parse().ok()?;
    if !unsigned.is_finite() {
        return None;
    }
    let double = if negative(literal.sign) {
        -unsigned
    } else {
        unsigned
    };
    Some(if double.fract() == 0.0 {
        format!("{double}.0")
    } else {
        double.to_string()
    })
}

/// The whole part and the nineteen fractional digits of an unsigned decimal, as the server's
/// `Decimal` reads them.
fn decimal_parts(text: &str) -> Option<(i64, String)> {
    let text = text.trim_end_matches("dec");
    let (whole, fraction) = text.split_once('.').unwrap_or((text, "0"));
    let whole: i64 = whole.parse().ok()?;
    fraction.parse::<u64>().ok()?;
    (fraction.len() <= DECIMAL_DIGITS).then(|| (whole, format!("{fraction:0<DECIMAL_DIGITS$}")))
}

fn decimal_of(literal: &SignedDecimalLiteral) -> Option<String> {
    let (whole, digits) = decimal_parts(&literal.decimal)?;
    let fraction = digits.trim_end_matches('0');
    let sign = if negative(literal.sign) && (whole != 0 || !fraction.is_empty()) {
        "-"
    } else {
        ""
    };
    let fraction = if fraction.is_empty() { "0" } else { fraction };
    Some(format!("{sign}{whole}.{fraction}dec"))
}

fn date_of(fragment: &DateFragment) -> Option<NaiveDate> {
    NaiveDate::from_ymd_opt(
        fragment.year.parse().ok()?,
        fragment.month.parse().ok()?,
        fragment.day.parse().ok()?,
    )
}

fn local_of(date: &DateFragment, time: &TimeFragment) -> Option<NaiveDateTime> {
    let second = match &time.second {
        Some(second) => second.parse().ok()?,
        None => 0,
    };
    let nano = match &time.second_fraction {
        Some(fraction) => {
            let missing = 9_u32.checked_sub(u32::try_from(fraction.len()).ok()?)?;
            fraction.parse::<u32>().ok()? * 10_u32.pow(missing)
        }
        None => 0,
    };
    let time = NaiveTime::from_hms_nano_opt(
        time.hour.parse().ok()?,
        time.minute.parse().ok()?,
        second,
        nano,
    )?;
    Some(NaiveDateTime::new(date_of(date)?, time))
}

fn zoned_of(literal: &DateTimeTZLiteral) -> Option<String> {
    let local = local_of(&literal.date, &literal.time)?;
    match &literal.timezone {
        TimeZone::IANA(name) => {
            // The server finds the zone whatever the case of its name, and prints its name.
            let zone = TZ_VARIANTS
                .iter()
                .find(|zone| zone.name().eq_ignore_ascii_case(name))?;
            // A local time the zone skips or repeats is refused.
            local.and_local_timezone(*zone).single()?;
            Some(format!("{} {}", local.format(STAMP), zone.name()))
        }
        TimeZone::ISO(offset) => {
            let offset = if offset.ends_with('Z') {
                FixedOffset::east_opt(0)?
            } else {
                FixedOffset::from_str(offset).ok()?
            };
            let instant = local.and_local_timezone(offset).single()?;
            Some(instant.format("%FT%T%.9f%:z").to_string())
        }
    }
}

/// A part of a duration that may be left out, which then counts nothing.
fn count<T: FromStr + Default>(part: Option<&IntegerLiteral>) -> Option<T> {
    part.map_or_else(|| Some(T::default()), |part| part.value.parse().ok())
}

/// The nanoseconds of a duration's time part. A second is read as a decimal. One finer than
/// a nanosecond has no spelling: the server drops what is finer without saying so.
fn nanos_of(time: &DurationTime) -> Option<u64> {
    let finer = |seconds: &str| matches!(seconds.split_once('.'), Some((_, fraction)) if fraction.len() > 9);
    if time
        .seconds
        .as_ref()
        .is_some_and(|seconds| finer(&seconds.value))
    {
        return None;
    }
    let hours = NANOS_PER_HOUR.checked_mul(count(time.hours.as_ref())?)?;
    let minutes = NANOS_PER_MINUTE.checked_mul(count(time.minutes.as_ref())?)?;
    let (seconds, fraction) = match &time.seconds {
        Some(seconds) => decimal_parts(&seconds.value)?,
        None => (0, String::new()),
    };
    let fraction: u64 = match fraction.get(..9) {
        Some(nanos) => nanos.parse().ok()?,
        None => 0,
    };
    let seconds = NANOS_PER_SECOND.checked_mul(u64::try_from(seconds).ok()?)?;
    hours
        .checked_add(minutes)?
        .checked_add(seconds)?
        .checked_add(fraction)
}

fn duration_of(literal: &DurationLiteral) -> Option<String> {
    let (months, days, nanos) = match literal {
        DurationLiteral::Weeks(weeks) => (0, 7_u32.checked_mul(count(Some(weeks))?)?, 0),
        DurationLiteral::DateAndTime(date, time) => {
            let years: u32 = count(date.years.as_ref())?;
            let months = years
                .checked_mul(12)?
                .checked_add(count(date.months.as_ref())?)?;
            let nanos = match time {
                Some(time) => nanos_of(time)?,
                None => 0,
            };
            (months, count(date.days.as_ref())?, nanos)
        }
        DurationLiteral::Time(time) => (0, 0, nanos_of(time)?),
    };
    (months <= MAX_MONTHS).then(|| duration_printed(months, days, nanos))
}

/// A duration of `months`, `days` and `nanos`, which TypeDB keeps apart, as it prints it:
/// months as years and months, nanoseconds as hours, minutes and seconds, each left out
/// when zero.
fn duration_printed(months: u32, days: u32, nanos: u64) -> String {
    if months == 0 && days == 0 && nanos == 0 {
        return "PT0S".to_owned();
    }
    let part = |count: u64, unit: &str| match count {
        0 => String::new(),
        count => format!("{count}{unit}"),
    };
    let date = [
        part(u64::from(months / 12), "Y"),
        part(u64::from(months % 12), "M"),
        part(u64::from(days), "D"),
    ]
    .concat();
    if nanos == 0 {
        return format!("P{date}");
    }
    let seconds = (nanos % NANOS_PER_MINUTE) / NANOS_PER_SECOND;
    let seconds = match nanos % NANOS_PER_SECOND {
        0 => part(seconds, "S"),
        fraction => format!("{seconds}.{fraction:09}S"),
    };
    let hours = part(nanos / NANOS_PER_HOUR, "H");
    let minutes = part((nanos % NANOS_PER_HOUR) / NANOS_PER_MINUTE, "M");
    format!("P{date}T{hours}{minutes}{seconds}")
}

#[cfg(test)]
mod tests {
    use super::*;

    // The table the shared case sends to the engine and to the server, row by row.
    include!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/migrations/spelling_table.rs"
    ));

    fn spelled(text: &str) -> Option<String> {
        server_spelling(&typeql::parse_value(text).ok()?)
    }

    #[test]
    fn every_spelling_of_a_value_is_the_one_the_server_prints() {
        for (_, sent, printed) in SPELLINGS {
            assert_eq!(spelled(sent).as_deref(), Some(*printed), "{sent}");
            // What the server prints is read back as itself.
            assert_eq!(spelled(printed).as_deref(), Some(*printed), "{printed}");
        }
    }

    #[test]
    fn a_literal_the_server_refuses_has_no_spelling() {
        for (_, sent) in REFUSED {
            assert_eq!(spelled(sent), None, "{sent}");
        }
    }

    #[test]
    fn a_string_is_left_to_its_dialect() {
        assert_eq!(spelled(r#""draft""#), None);
    }
}
