// How TypeDB 3.15.0 spells the values a constraint names: one table, read by the unit tests
// of `server_spelling` (through `include!`) and by the shared case that sends every row to
// the engine and to the server, so a spelling ported wrong fails on both.

use fundamental_core::model::typeql::ValueType;

/// The value type a literal is declared on, the literal as a developer may spell it, and the
/// literal as the server prints the value back.
pub const SPELLINGS: &[(ValueType, &str, &str)] = &[
    (ValueType::Boolean, "true", "true"),
    (ValueType::Boolean, "false", "false"),
    // An integer: no sign for a positive, no leading zero, the whole range of an `i64`.
    (ValueType::Integer, "7", "7"),
    (ValueType::Integer, "007", "7"),
    (ValueType::Integer, "+7", "7"),
    (ValueType::Integer, "-7", "-7"),
    (ValueType::Integer, "-0", "0"),
    (
        ValueType::Integer,
        "9223372036854775807",
        "9223372036854775807",
    ),
    (
        ValueType::Integer,
        "-9223372036854775808",
        "-9223372036854775808",
    ),
    // A double: never an exponent, the shortest digits that give the value back, and `.0`
    // on a whole number. A literal keeps its kind: an integer on a double stays one.
    (ValueType::Double, "1.5", "1.5"),
    (ValueType::Double, "2.0", "2.0"),
    (ValueType::Double, "1e3", "1000.0"),
    (ValueType::Double, "1E3", "1000.0"),
    (ValueType::Double, "1e+2", "100.0"),
    (ValueType::Double, "1.5e-3", "0.0015"),
    (ValueType::Double, "0.10", "0.1"),
    (ValueType::Double, "+2.50", "2.5"),
    (ValueType::Double, "-3.0", "-3.0"),
    (ValueType::Double, "-0.0", "-0.0"),
    (ValueType::Double, "1e21", "1000000000000000000000.0"),
    (ValueType::Double, "1e-7", "0.0000001"),
    (
        ValueType::Double,
        "0.1000000000000000055511151231257827",
        "0.1",
    ),
    (
        ValueType::Double,
        "123456789.123456789",
        "123456789.12345679",
    ),
    (ValueType::Double, "4", "4"),
    // A decimal: at least one fractional digit, no trailing zero, up to nineteen digits.
    (ValueType::Decimal, "1dec", "1.0dec"),
    (ValueType::Decimal, "1.0dec", "1.0dec"),
    (ValueType::Decimal, "1.50dec", "1.5dec"),
    (ValueType::Decimal, "007.25dec", "7.25dec"),
    (ValueType::Decimal, "+3.10dec", "3.1dec"),
    (ValueType::Decimal, "-2dec", "-2.0dec"),
    (ValueType::Decimal, "-0.5dec", "-0.5dec"),
    (ValueType::Decimal, "-2.5dec", "-2.5dec"),
    (ValueType::Decimal, "-0dec", "0.0dec"),
    (
        ValueType::Decimal,
        "0.0000000000000000001dec",
        "0.0000000000000000001dec",
    ),
    (
        ValueType::Decimal,
        "9223372036854775807.9dec",
        "9223372036854775807.9dec",
    ),
    // A date: four digits of the year, signed outside 0000 to 9999.
    (ValueType::Date, "2024-01-02", "2024-01-02"),
    (ValueType::Date, "+2024-01-02", "2024-01-02"),
    (ValueType::Date, "0044-03-15", "0044-03-15"),
    (ValueType::Date, "-0044-03-15", "-0044-03-15"),
    (ValueType::Date, "+12345-06-07", "+12345-06-07"),
    // A date and time: always its seconds and nine fractional digits.
    (
        ValueType::Datetime,
        "2024-01-02T03:04",
        "2024-01-02T03:04:00.000000000",
    ),
    (
        ValueType::Datetime,
        "2024-01-02T03:04:05",
        "2024-01-02T03:04:05.000000000",
    ),
    (
        ValueType::Datetime,
        "2024-01-02T03:04:05.1",
        "2024-01-02T03:04:05.100000000",
    ),
    (
        ValueType::Datetime,
        "2024-01-02T03:04:05.123456789",
        "2024-01-02T03:04:05.123456789",
    ),
    (
        ValueType::Datetime,
        "+2024-01-02T23:59:59.000",
        "2024-01-02T23:59:59.000000000",
    ),
    (ValueType::Datetime, "2024-01-02", "2024-01-02"),
    // A zoned date and time: an offset as `+hh:mm`, a zone by its name in the zone's own case.
    (
        ValueType::DatetimeTz,
        "2024-01-02T03:04:05Z",
        "2024-01-02T03:04:05.000000000+00:00",
    ),
    (
        ValueType::DatetimeTz,
        "2024-01-02T03:04Z",
        "2024-01-02T03:04:00.000000000+00:00",
    ),
    (
        ValueType::DatetimeTz,
        "2024-01-02T03:04:05+01:00",
        "2024-01-02T03:04:05.000000000+01:00",
    ),
    (
        ValueType::DatetimeTz,
        "2024-01-02T03:04:05+0100",
        "2024-01-02T03:04:05.000000000+01:00",
    ),
    (
        ValueType::DatetimeTz,
        "2024-01-02T03:04:05-0530",
        "2024-01-02T03:04:05.000000000-05:30",
    ),
    (
        ValueType::DatetimeTz,
        "2024-01-02T03:04:05-00:00",
        "2024-01-02T03:04:05.000000000+00:00",
    ),
    (
        ValueType::DatetimeTz,
        "2024-07-02T03:04:05.5 Europe/London",
        "2024-07-02T03:04:05.500000000 Europe/London",
    ),
    (
        ValueType::DatetimeTz,
        "2024-01-02T03:04:05 EUROPE/London",
        "2024-01-02T03:04:05.000000000 Europe/London",
    ),
    (
        ValueType::DatetimeTz,
        "2024-01-02T03:04 America/Argentina/Buenos_Aires",
        "2024-01-02T03:04:00.000000000 America/Argentina/Buenos_Aires",
    ),
    (
        ValueType::DatetimeTz,
        "2024-01-02T03:04:05 UTC",
        "2024-01-02T03:04:05.000000000 UTC",
    ),
    // A duration: months, days and nanoseconds, kept apart. Twelve months are a year and
    // sixty minutes an hour, but a week is seven days and a day is never hours.
    (ValueType::Duration, "P1W", "P7D"),
    (ValueType::Duration, "P12M", "P1Y"),
    (ValueType::Duration, "P1Y14M", "P2Y2M"),
    (ValueType::Duration, "P0Y1D", "P1D"),
    (ValueType::Duration, "P40D", "P40D"),
    (ValueType::Duration, "PT60M", "PT1H"),
    (ValueType::Duration, "PT24H", "PT24H"),
    (ValueType::Duration, "PT90S", "PT1M30S"),
    (ValueType::Duration, "PT3600S", "PT1H"),
    (ValueType::Duration, "PT1.5S", "PT1.500000000S"),
    (ValueType::Duration, "PT0.5S", "PT0.500000000S"),
    (ValueType::Duration, "PT1H0M0.5S", "PT1H0.500000000S"),
    (ValueType::Duration, "PT0S", "PT0S"),
    (ValueType::Duration, "P0D", "PT0S"),
    (ValueType::Duration, "P0W", "PT0S"),
    (ValueType::Duration, "P1DT0S", "P1D"),
    (
        ValueType::Duration,
        "P1Y2M3DT4H5M6.789S",
        "P1Y2M3DT4H5M6.789000000S",
    ),
];

/// Literals the grammar takes and the server refuses when they are defined: they have no
/// spelling to compare, and never reach a schema.
pub const REFUSED: &[(ValueType, &str)] = &[
    (ValueType::Integer, "9223372036854775808"),
    (ValueType::Double, "1e999"),
    (ValueType::Decimal, "1.00000000000000000001dec"),
    (ValueType::Date, "2024-02-30"),
    (ValueType::Datetime, "2024-01-02T03:04:60"),
    (ValueType::Datetime, "2024-01-02T24:00:00"),
    // An offset says its minutes.
    (ValueType::DatetimeTz, "2024-01-02T03:04:05+01"),
    (ValueType::DatetimeTz, "2024-01-02T03:04:05 Mars/Phobos"),
    // A local time the zone skips, and one it repeats.
    (ValueType::DatetimeTz, "2024-03-31T01:30:00 Europe/London"),
    (ValueType::DatetimeTz, "2024-10-27T01:30:00 Europe/London"),
];
