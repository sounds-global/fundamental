//! Whatever valid spelling a model gives a constraint's value, the schema TypeDB's engine
//! answers for it is the model's.
//!
//! Literals of every value type are generated from a fixed seed, in the spellings the grammar
//! allows (signs, leading and trailing zeros, exponents, offsets, zone names in any case,
//! durations in any units), and each is listed by an attribute type of its own. After they
//! are defined as written, the live schema must be the model, with nothing to migrate.

use fundamental_core::model::typeql::{AttributeType, StringLiteral, ValueConstraint, ValueType};
use fundamental_typeql::migration::{
    MigrationFile, SchemaModel, TypeqlMigrator, TypeqlSchema, live_schema,
};
use fundamental_typeql_memory::MemoryTypedb;
use proptest::option;
use proptest::prelude::{Just, Strategy, prop_oneof};
use proptest::sample::select;
use proptest::strategy::ValueTree;
use proptest::test_runner::TestRunner;

/// How many literals of each value type are generated.
const LITERALS: usize = 48;

fn integers() -> impl Strategy<Value = String> {
    "[+-]?0{0,2}[0-9]{1,18}"
}

fn doubles() -> impl Strategy<Value = String> {
    prop_oneof![
        "[+-]?0{0,2}[0-9]{1,9}\\.[0-9]{1,12}",
        "[+-]?[0-9]{1,6}(\\.[0-9]{1,8})?[eE][+-]?[0-9]{1,2}",
    ]
}

fn decimals() -> impl Strategy<Value = String> {
    "[+-]?0{0,2}[0-9]{1,18}(\\.[0-9]{1,19})?dec"
}

/// A date that exists in every month, in a year written with four digits or with a sign.
fn dates() -> impl Strategy<Value = String> {
    let years = prop_oneof!["[0-9]{4}", "[+-][0-9]{1,5}"];
    (years, 1..=12_u32, 1..=28_u32)
        .prop_map(|(year, month, day)| format!("{year}-{month:02}-{day:02}"))
}

/// A time of day, with or without its seconds and their fraction.
fn times() -> impl Strategy<Value = String> {
    let seconds = option::of((0..60_u32, option::of("[0-9]{1,9}")));
    (0..24_u32, 0..60_u32, seconds).prop_map(|(hour, minute, seconds)| {
        let seconds = match seconds {
            Some((second, Some(fraction))) => format!(":{second:02}.{fraction}"),
            Some((second, None)) => format!(":{second:02}"),
            None => String::new(),
        };
        format!("{hour:02}:{minute:02}{seconds}")
    })
}

fn datetimes() -> impl Strategy<Value = String> {
    (dates(), times()).prop_map(|(date, time)| format!("{date}T{time}"))
}

/// A date and time with an offset in each form the grammar takes, or in a zone that neither
/// skips nor repeats a local time in the years generated for it, named in any case.
fn zoned() -> impl Strategy<Value = String> {
    let offsets = prop_oneof![
        Just("Z".to_owned()),
        ("[+-]", 0..24_u32, 0..60_u32, select(vec![":", ""]))
            .prop_map(|(sign, hour, minute, colon)| format!("{sign}{hour:02}{colon}{minute:02}")),
    ];
    let offset = (datetimes(), offsets).prop_map(|(local, offset)| format!("{local}{offset}"));
    let zones = select(vec![
        "UTC",
        "Asia/Tokyo",
        "ASIA/TOKYO",
        "Asia/TOKYO",
        "Africa/Lagos",
        "AFRICA/Lagos",
        "America/Argentina/Buenos_Aires",
    ]);
    let named = (2010..2030_u32, 1..=12_u32, 1..=28_u32, times(), zones).prop_map(
        |(year, month, day, time, zone)| format!("{year}-{month:02}-{day:02}T{time} {zone}"),
    );
    prop_oneof![offset, named]
}

/// A duration in weeks, or of any parts in their order, each of any size.
fn durations() -> impl Strategy<Value = String> {
    let part = || option::of(0..5000_u32);
    let seconds = option::of("[0-9]{1,5}(\\.[0-9]{1,9})?");
    let parts = (part(), part(), part(), part(), part(), seconds).prop_map(
        |(years, months, days, hours, minutes, seconds)| {
            let written = |count: Option<u32>, unit: &str| {
                count.map_or_else(String::new, |count| format!("{count}{unit}"))
            };
            let date = [
                written(years, "Y"),
                written(months, "M"),
                written(days, "D"),
            ]
            .concat();
            let seconds = seconds.map_or_else(String::new, |seconds| format!("{seconds}S"));
            let time = [written(hours, "H"), written(minutes, "M"), seconds].concat();
            match (date.is_empty(), time.is_empty()) {
                (true, true) => "PT0S".to_owned(),
                (_, true) => format!("P{date}"),
                (_, false) => format!("P{date}T{time}"),
            }
        },
    );
    prop_oneof![(0..5000_u32).prop_map(|weeks| format!("P{weeks}W")), parts]
}

/// A string of what needs escaping, one way written and another way printed, that TypeDB can
/// print back.
fn strings() -> impl Strategy<Value = String> {
    "[ab \\\\\"'\n\t#é☃]{1,8}"
        .prop_filter("printable", |value| StringLiteral::check(value).is_ok())
        .prop_map(|value| StringLiteral(&value).to_string())
}

/// A value kept for the life of the test binary: a declared type borrows its parts for good.
fn kept<T: ?Sized>(owned: Box<T>) -> &'static T {
    Box::leak(owned)
}

/// `LITERALS` attribute types of `value`, each listing one generated literal.
fn listings(
    runner: &mut TestRunner,
    value: ValueType,
    literals: impl Strategy<Value = String>,
) -> Vec<AttributeType> {
    (0..LITERALS)
        .map(|at| {
            let literal = literals.new_tree(runner).expect("a literal").current();
            let values: &'static [&'static str] = kept(Box::new([kept(literal.into_boxed_str())]));
            AttributeType {
                label: kept(
                    format!("{value}-{at}")
                        .replace("datetime-tz", "zoned")
                        .into_boxed_str(),
                ),
                sub: None,
                is_abstract: false,
                value,
                constraints: kept(Box::new([ValueConstraint::Values(values)])),
                independent: false,
            }
        })
        .collect()
}

/// The types of this run: the same ones every run, since the seed is fixed.
fn generated() -> Vec<AttributeType> {
    let mut runner = TestRunner::deterministic();
    let runner = &mut runner;
    [
        listings(runner, ValueType::Integer, integers()),
        listings(runner, ValueType::Double, doubles()),
        listings(runner, ValueType::Decimal, decimals()),
        listings(runner, ValueType::Date, dates()),
        listings(runner, ValueType::Datetime, datetimes()),
        listings(runner, ValueType::DatetimeTz, zoned()),
        listings(runner, ValueType::Duration, durations()),
        listings(runner, ValueType::String, strings()),
    ]
    .concat()
}

#[tokio::test(flavor = "multi_thread")]
async fn generated_spellings_are_read_back_as_the_model() {
    let types = generated();
    let pool = MemoryTypedb::new().expect("a memory database").pool();
    // As a model's own `define` writes each type: in the spelling it was given.
    let statements: Vec<String> = types
        .iter()
        .map(|declared| format!("define {declared}"))
        .collect();
    let file = MigrationFile::new("0001_generated", statements.join("\n")).expect("a migration");
    TypeqlMigrator::new(pool.clone())
        .apply_all(&[file])
        .await
        .unwrap_or_else(|error| panic!("a generated literal was refused: {error:?}"));

    let schema = types.iter().fold(TypeqlSchema::new(), |schema, declared| {
        schema.attribute_type(*declared)
    });
    let live = live_schema(&pool).await.expect("read");
    let model = schema.model().expect("one schema");
    for declared in &types {
        assert_eq!(
            written_of(&live, declared.label),
            written_of(&model, declared.label),
            "{declared}"
        );
    }
    assert_eq!(live, model);
    assert!(schema.drift_from(&live).expect("compared").is_empty());
}

/// How `schema` writes the type `label`, to show the one literal that differs.
fn written_of(schema: &SchemaModel, label: &str) -> Option<String> {
    let declared = format!("attribute {label},");
    schema
        .to_string()
        .lines()
        .find(|line| line.trim_start().starts_with(&declared))
        .map(str::to_owned)
}
