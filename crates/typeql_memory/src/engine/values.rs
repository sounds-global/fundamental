//! Values between the engine's own type and [`Value`], and as the JSON of a document.

use std::borrow::Cow;

use chrono::DateTime;
use fundamental_core::model::typeql::Value;
use fundamental_typeql::{TypeqlError, TypeqlResult};
use serde_json::Value as Json;
use typedb_encoding::value::{
    decimal_value::{Decimal, FRACTIONAL_PART_DENOMINATOR_LOG10},
    duration_value::{Duration, MONTHS_PER_YEAR, NANOS_PER_HOUR, NANOS_PER_MINUTE, NANOS_PER_SEC},
    timezone::TimeZone,
    value::Value as EngineValue,
};

/// An engine value as the one value type that crosses the backend seam.
///
/// A datetime-tz in a named zone keeps its instant and its offset; the zone's name is lost.
/// A decimal, a duration and a struct are refused by the name the driver gives their type.
pub(crate) fn from_engine(value: &EngineValue<'_>) -> TypeqlResult<Value> {
    match value {
        EngineValue::Boolean(boolean) => Ok(Value::Boolean(*boolean)),
        EngineValue::Integer(integer) => Ok(Value::Integer(*integer)),
        EngineValue::Double(double) => Ok(Value::Double(*double)),
        EngineValue::String(string) => Ok(Value::String(string.to_string())),
        EngineValue::Date(date) => Ok(Value::Date(*date)),
        EngineValue::DateTime(datetime) => Ok(Value::Datetime(*datetime)),
        EngineValue::DateTimeTZ(datetime) => Ok(Value::DatetimeTz(datetime.fixed_offset())),
        EngineValue::Decimal(_) => Err(unsupported("decimal")),
        EngineValue::Duration(_) => Err(unsupported("duration")),
        EngineValue::Struct(_) => Err(unsupported("struct")),
    }
}

/// The refusal of a value no model field holds, as the driver's backend words it.
pub(crate) fn unsupported(value_type: &str) -> TypeqlError {
    TypeqlError::UnsupportedValue {
        value_type: value_type.to_owned(),
    }
}

/// A value as the engine takes it for a variable of a `given` stage.
pub(crate) fn to_engine(value: &Value) -> TypeqlResult<EngineValue<'static>> {
    match value {
        Value::Boolean(boolean) => Ok(EngineValue::Boolean(*boolean)),
        Value::Integer(integer) => Ok(EngineValue::Integer(*integer)),
        Value::Double(double) => Ok(EngineValue::Double(*double)),
        Value::String(string) => Ok(EngineValue::String(Cow::Owned(string.clone()))),
        Value::Date(date) => Ok(EngineValue::Date(*date)),
        Value::Datetime(datetime) => Ok(EngineValue::DateTime(*datetime)),
        Value::DatetimeTz(datetime) => Ok(EngineValue::DateTimeTZ(
            datetime.with_timezone(&TimeZone::Fixed(*datetime.offset())),
        )),
        other => Err(unsupported(&other.value_type().to_string())),
    }
}

/// An engine value as a driver's `ConceptDocument::into_json` writes it: a boolean, an
/// integer, a double and a string as themselves, every other value type as a string.
pub(crate) fn to_json(value: &EngineValue<'_>) -> TypeqlResult<Json> {
    match value {
        EngineValue::Boolean(boolean) => Ok(Json::Bool(*boolean)),
        EngineValue::Integer(integer) => Ok(Json::from(*integer)),
        EngineValue::Double(double) => Ok(Json::from(*double)),
        EngineValue::String(string) => Ok(Json::String(string.to_string())),
        EngineValue::Decimal(decimal) => Ok(Json::String(decimal_text(*decimal))),
        EngineValue::Date(date) => Ok(Json::String(date.format("%Y-%m-%d").to_string())),
        EngineValue::DateTime(datetime) => {
            Ok(Json::String(datetime.format("%FT%T%.9f").to_string()))
        }
        EngineValue::DateTimeTZ(datetime) => Ok(Json::String(datetime_tz_text(datetime))),
        EngineValue::Duration(duration) => Ok(Json::String(duration_text(*duration))),
        EngineValue::Struct(_) => Err(unsupported("struct")),
    }
}

/// A datetime-tz as the driver prints it: the zone's name after a space, or its offset.
fn datetime_tz_text(datetime: &DateTime<TimeZone>) -> String {
    match datetime.timezone() {
        TimeZone::IANA(zone) => format!("{} {}", datetime.format("%FT%T%.9f"), zone.name()),
        TimeZone::Fixed(_) => datetime.format("%FT%T%.9f%:z").to_string(),
    }
}

/// A decimal as the driver prints it: `2.0` when whole, else its digits and `dec`.
fn decimal_text(decimal: Decimal) -> String {
    let denominator = 10u64.pow(FRACTIONAL_PART_DENOMINATOR_LOG10);
    let (whole, fraction) = (decimal.integer_part(), decimal.fractional_part());
    if fraction == 0 {
        return format!("{whole}.0");
    }
    // A negative decimal is held as its floor and a positive fraction.
    let (sign, whole, fraction) = if whole < 0 {
        ("-", (whole + 1).unsigned_abs(), denominator - fraction)
    } else {
        ("", whole.unsigned_abs(), fraction)
    };
    let mut digits = fraction;
    let mut width = FRACTIONAL_PART_DENOMINATOR_LOG10 as usize;
    while digits.is_multiple_of(10) {
        digits /= 10;
        width -= 1;
    }
    format!("{sign}{whole}.{digits:0width$}dec")
}

/// A duration as the driver prints it, in ISO 8601: `P1Y2M3DT4H5M6.000000007S`.
fn duration_text(duration: Duration) -> String {
    let Duration {
        months,
        days,
        nanos,
    } = duration;
    if months == 0 && days == 0 && nanos == 0 {
        return "PT0S".to_owned();
    }
    let mut text = String::from("P");
    let mut part = |amount: u64, unit: &str| {
        if amount > 0 {
            text.push_str(&format!("{amount}{unit}"));
        }
    };
    part(u64::from(months / MONTHS_PER_YEAR), "Y");
    part(u64::from(months % MONTHS_PER_YEAR), "M");
    part(u64::from(days), "D");
    if nanos > 0 {
        text.push('T');
        let mut part = |amount: u64, unit: &str| {
            if amount > 0 {
                text.push_str(&format!("{amount}{unit}"));
            }
        };
        part(nanos / NANOS_PER_HOUR, "H");
        part((nanos % NANOS_PER_HOUR) / NANOS_PER_MINUTE, "M");
        let seconds = (nanos % NANOS_PER_MINUTE) / NANOS_PER_SEC;
        match nanos % NANOS_PER_SEC {
            0 => part(seconds, "S"),
            fraction => text.push_str(&format!("{seconds}.{fraction:09}S")),
        }
    }
    text
}

#[cfg(test)]
mod tests {
    use chrono::{FixedOffset, NaiveDate, TimeZone as _};

    use super::*;

    fn text(value: &EngineValue<'_>) -> String {
        match to_json(value) {
            Ok(Json::String(text)) => text,
            other => panic!("not a string: {other:?}"),
        }
    }

    #[test]
    fn every_supported_value_survives_the_engine_and_back() {
        let date = NaiveDate::from_ymd_opt(2024, 2, 29).unwrap();
        let datetime = date.and_hms_nano_opt(1, 2, 3, 4).unwrap();
        let zoned = FixedOffset::east_opt(3600)
            .unwrap()
            .from_utc_datetime(&datetime);
        for value in [
            Value::Boolean(true),
            Value::Integer(-7),
            Value::Double(0.5),
            Value::String("a \"b\" $c\n".into()),
            Value::Date(date),
            Value::Datetime(datetime),
            Value::DatetimeTz(zoned),
        ] {
            assert_eq!(from_engine(&to_engine(&value).unwrap()).unwrap(), value);
        }
    }

    #[test]
    fn a_decimal_a_duration_and_a_struct_are_refused_by_name() {
        let decimal = from_engine(&EngineValue::Decimal(Decimal::new(1, 0))).unwrap_err();
        assert!(
            matches!(&decimal, TypeqlError::UnsupportedValue { value_type } if value_type == "decimal"),
            "{decimal:?}"
        );
        let duration = from_engine(&EngineValue::Duration(Duration::days(1))).unwrap_err();
        assert!(
            matches!(&duration, TypeqlError::UnsupportedValue { value_type } if value_type == "duration"),
            "{duration:?}"
        );
    }

    #[test]
    fn a_decimal_is_written_as_the_driver_writes_it() {
        let half = 5 * 10u64.pow(FRACTIONAL_PART_DENOMINATOR_LOG10 - 1);
        assert_eq!(text(&EngineValue::Decimal(Decimal::new(2, 0))), "2.0");
        assert_eq!(text(&EngineValue::Decimal(Decimal::new(2, half))), "2.5dec");
        assert_eq!(
            text(&EngineValue::Decimal(Decimal::new(-3, half))),
            "-2.5dec"
        );
        assert_eq!(
            text(&EngineValue::Decimal(Decimal::new(0, half / 100))),
            "0.005dec"
        );
    }

    #[test]
    fn a_duration_is_written_in_iso_8601() {
        assert_eq!(text(&EngineValue::Duration(Duration::nanos(0))), "PT0S");
        assert_eq!(text(&EngineValue::Duration(Duration::months(14))), "P1Y2M");
        assert_eq!(
            text(&EngineValue::Duration(Duration::seconds(3661))),
            "PT1H1M1S"
        );
        let fraction = Duration::days(3)
            .checked_add(Duration::nanos(6_000_000_007))
            .unwrap();
        assert_eq!(text(&EngineValue::Duration(fraction)), "P3DT6.000000007S");
    }

    #[test]
    fn dates_and_times_are_written_as_strings_with_nine_fraction_digits() {
        let date = NaiveDate::from_ymd_opt(2024, 2, 29).unwrap();
        let datetime = date.and_hms_opt(1, 2, 3).unwrap();
        assert_eq!(text(&EngineValue::Date(date)), "2024-02-29");
        assert_eq!(
            text(&EngineValue::DateTime(datetime)),
            "2024-02-29T01:02:03.000000000"
        );
        let offset = FixedOffset::east_opt(3600).unwrap();
        let zoned = TimeZone::Fixed(offset).from_utc_datetime(&datetime);
        assert_eq!(
            text(&EngineValue::DateTimeTZ(zoned)),
            "2024-02-29T02:02:03.000000000+01:00"
        );
    }

    #[test]
    fn plain_values_are_written_as_themselves() {
        assert_eq!(
            to_json(&EngineValue::Boolean(true)).unwrap(),
            Json::Bool(true)
        );
        assert_eq!(to_json(&EngineValue::Integer(3)).unwrap(), Json::from(3));
        assert_eq!(to_json(&EngineValue::Double(0.5)).unwrap(), Json::from(0.5));
        assert_eq!(
            to_json(&EngineValue::String("a".into())).unwrap(),
            Json::from("a")
        );
    }
}
