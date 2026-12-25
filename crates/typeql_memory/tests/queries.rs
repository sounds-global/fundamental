//! What TypeQL the memory TypeDB runs: everything the engine does, through the public API.

mod support;

use chrono::{FixedOffset, NaiveDate, TimeZone};
use fundamental_core::model::typeql::Value;
use fundamental_typeql_memory::{Answer, Concept, ENGINE_VERSION, TransactionKind};
use serde_json::json;
use support::{database, documents, graph, read, rows, strings, text};

#[test]
fn the_engine_version_is_the_pinned_server_version() {
    assert_eq!(ENGINE_VERSION, "3.15.0");
}

#[test]
fn a_schema_query_answers_done() {
    let database = database("define attribute name value string;");
    let mut schema = database.begin(TransactionKind::Schema).unwrap();

    let answer = schema
        .query("define entity person, owns name;", &[])
        .unwrap();

    assert_eq!(answer, Answer::Done);
}

#[test]
fn an_insert_answers_the_inserted_instance_with_its_type() {
    let database = graph();
    let mut write = database.begin(TransactionKind::Write).unwrap();

    let inserted = rows(&mut write, r#"insert $n isa node, has name "e";"#);

    assert_eq!(inserted.len(), 1);
    assert_eq!(
        inserted[0].columns(),
        [(
            "n".to_owned(),
            Concept::Entity {
                label: "node".into()
            }
        )]
    );
}

#[test]
fn a_given_string_with_quotes_a_dollar_and_a_newline_is_stored_as_it_is() {
    let database = graph();
    let hostile = "say \"hi\" to $x\nand '; delete $n;";
    let mut write = database.begin(TransactionKind::Write).unwrap();
    write
        .query(
            "given $name: string; insert $n isa node, has name == $name;",
            &[("name", text(hostile))],
        )
        .unwrap();
    write.commit().unwrap();

    let mut read = database.begin(TransactionKind::Read).unwrap();
    let query = "given $name: string; match $n isa node, has name $found; $found == $name;";
    let Answer::Rows(found) = read.query(query, &[("$name", text(hostile))]).unwrap() else {
        panic!("a match answers rows");
    };

    assert_eq!(strings(&found, "found"), [hostile]);
}

#[test]
fn rows_come_with_labels_and_values_and_columns_sorted_by_name() {
    let database = graph();

    let found = read(
        &database,
        r#"match $n isa node, has name $name, has age $age; $name == "b";"#,
    );

    assert_eq!(found.len(), 1);
    assert_eq!(
        found[0].columns(),
        [
            (
                "age".to_owned(),
                Concept::Attribute {
                    label: "age".into(),
                    value: Value::Integer(2)
                }
            ),
            (
                "n".to_owned(),
                Concept::Entity {
                    label: "node".into()
                }
            ),
            (
                "name".to_owned(),
                Concept::Attribute {
                    label: "name".into(),
                    value: text("b")
                }
            ),
        ]
    );
}

#[test]
fn every_supported_value_type_is_stored_and_read_back() {
    let database = database(
        "define
          attribute flag value boolean; attribute amount value integer; attribute ratio value double;
          attribute title value string; attribute born value date; attribute seen value datetime;
          attribute met value datetime-tz;
          entity thing, owns flag, owns amount, owns ratio, owns title, owns born, owns seen, owns met;",
    );
    let born = NaiveDate::from_ymd_opt(2024, 2, 29).unwrap();
    let seen = born.and_hms_nano_opt(23, 59, 58, 123_456_789).unwrap();
    let met = FixedOffset::east_opt(2 * 3600)
        .unwrap()
        .from_local_datetime(&seen)
        .unwrap();
    let given = [
        ("flag", Value::Boolean(true)),
        ("amount", Value::Integer(i64::MIN)),
        ("ratio", Value::Double(-0.125)),
        ("title", text("ünïcödé ✓")),
        ("born", Value::Date(born)),
        ("seen", Value::Datetime(seen)),
        ("met", Value::DatetimeTz(met)),
    ];
    let mut write = database.begin(TransactionKind::Write).unwrap();
    write
        .query(
            "given $flag: boolean, $amount: integer, $ratio: double, $title: string, $born: date,
               $seen: datetime, $met: datetime-tz;
             insert $t isa thing, has flag == $flag, has amount == $amount, has ratio == $ratio,
               has title == $title, has born == $born, has seen == $seen, has met == $met;",
            &given,
        )
        .unwrap();
    write.commit().unwrap();

    let found = read(
        &database,
        "match $t isa thing, has flag $flag, has amount $amount, has ratio $ratio, has title $title,
           has born $born, has seen $seen, has met $met;",
    );

    assert_eq!(found.len(), 1);
    for (name, value) in &given {
        assert_eq!(found[0].value(name), Some(value), "${name}");
        assert_eq!(found[0].get(name).and_then(Concept::label), Some(*name));
    }
    let Some(Value::DatetimeTz(read_back)) = found[0].value("met") else {
        panic!("a datetime-tz")
    };
    assert_eq!(read_back.offset(), met.offset());
}

#[test]
fn a_recursive_function_over_a_cycle_ends_with_every_reachable_node_once() {
    let database = graph();

    let reached = read(
        &database,
        r#"match $a isa node, has name "b"; let $r in reachable_from($a); $r has name $name;
           select $name; sort $name;"#,
    );

    assert_eq!(strings(&reached, "name"), ["a", "b", "c", "d"]);
}

#[test]
fn a_node_with_no_link_out_reaches_nothing() {
    let database = graph();

    let reached = read(
        &database,
        r#"match $a isa node, has name "d"; let $r in reachable_from($a);"#,
    );

    assert!(reached.is_empty());
}

#[test]
fn reduce_counts_by_group() {
    let database = graph();

    let counted = read(
        &database,
        "match $l isa link, links (src: $s, dst: $d); $s has name $from;
         reduce $links = count groupby $from; sort $from;",
    );

    assert_eq!(strings(&counted, "from"), ["a", "b", "c"]);
    let counts: Vec<_> = counted
        .iter()
        .map(|row| row.get("links").cloned())
        .collect();
    let count = |links| Some(Concept::Value(Value::Integer(links)));
    assert_eq!(counts, [count(1), count(1), count(2)]);
}

#[test]
fn fetch_answers_documents_with_all_attributes_a_list_a_subquery_and_a_function_call() {
    let database = graph();

    let fetched = documents(
        &database,
        r#"match $n isa node, has name $name; sort $name; limit 2;
           fetch {
             "name": $name,
             "all": { $n.* },
             "age": $n.age,
             "nicks": [ $n.nick ],
             "reachable": [
               match let $r in reachable_from($n); $r has name $rn; sort $rn; return { $rn };
             ],
             "count": ( match let $r in reachable_from($n); return count; )
           };"#,
    );

    assert_eq!(
        fetched,
        [
            json!({
                "name": "a", "all": { "name": "a", "age": 1, "nick": ["ay"] }, "age": 1,
                "nicks": ["ay"], "reachable": ["a", "b", "c", "d"], "count": 4,
            }),
            json!({
                "name": "b", "all": { "name": "b", "age": 2 }, "age": 2,
                "nicks": [], "reachable": ["a", "b", "c", "d"], "count": 4,
            }),
        ]
    );
}

#[test]
fn fetch_answers_null_for_an_attribute_the_instance_does_not_have() {
    let database = graph();

    let fetched = documents(
        &database,
        r#"match $n isa node, has name "d"; fetch { "age": $n.age };"#,
    );

    assert_eq!(fetched, [json!({ "age": null })]);
}

#[test]
fn fetch_writes_dates_decimals_and_durations_as_the_strings_a_driver_gives() {
    let database = database("define attribute name value string; entity person, owns name;");

    let fetched = documents(
        &database,
        r#"match let $day = 2024-02-29; let $at = 2024-02-29T10:30:00; let $zoned = 2024-02-29T10:30:00+02:00;
             let $price = 12.50dec; let $whole = 3.0dec; let $long = P1Y2M3DT4H5M6S;
           fetch { "day": $day, "at": $at, "zoned": $zoned, "price": $price, "whole": $whole, "long": $long };"#,
    );

    assert_eq!(
        fetched,
        [json!({
            "day": "2024-02-29",
            "at": "2024-02-29T10:30:00.000000000",
            "zoned": "2024-02-29T10:30:00.000000000+02:00",
            "price": "12.5dec",
            "whole": "3.0",
            "long": "P1Y2M3DT4H5M6S",
        })]
    );
}

#[test]
fn a_decimal_in_a_row_is_refused_by_name() {
    let database = database("define attribute name value string;");
    let mut read = database.begin(TransactionKind::Read).unwrap();

    let error = read.query("match let $price = 12.50dec;", &[]).unwrap_err();

    assert_eq!(error.code(), "TYPEQL_MEMORY_004");
    assert_eq!(error.to_string(), "a decimal cannot cross this API yet");
    assert!(read.is_open());
}

#[test]
fn or_matches_either_branch() {
    let database = graph();

    let found = read(
        &database,
        r#"match $n isa node, has name $name; { $name == "a"; } or { $n has age 3; }; select $name; sort $name;"#,
    );

    assert_eq!(strings(&found, "name"), ["a", "c"]);
}

#[test]
fn not_leaves_out_what_matches_the_negation() {
    let database = graph();

    let found = read(
        &database,
        "match $n isa node, has name $name; not { $n has age $age; };",
    );

    assert_eq!(strings(&found, "name"), ["d"]);
}

#[test]
fn try_leaves_an_optional_variable_unbound() {
    let database = graph();

    let found = read(
        &database,
        "match $n isa node, has name $name; try { $n has age $age; }; select $name, $age; sort $name;",
    );

    assert_eq!(strings(&found, "name"), ["a", "b", "c", "d"]);
    assert_eq!(found[0].value("age"), Some(&Value::Integer(1)));
    assert_eq!(found[3].get("age"), Some(&Concept::None));
}

#[test]
fn type_variables_answer_types_with_their_labels() {
    let database = graph();

    let found = read(
        &database,
        r#"match $n isa $type, has $owned "d"; $l isa link, links ($role: $n); select $type, $owned, $role;"#,
    );

    assert_eq!(
        found[0].columns(),
        [
            (
                "owned".to_owned(),
                Concept::AttributeType {
                    label: "name".into()
                }
            ),
            (
                "role".to_owned(),
                Concept::RoleType {
                    label: "link:dst".into()
                }
            ),
            (
                "type".to_owned(),
                Concept::EntityType {
                    label: "node".into()
                }
            ),
        ]
    );
}

const PAGES: &str = "define
  attribute id @abstract, value string;
  attribute page-id sub id;
  entity page, owns page-id @key, plays viewing:viewer;
  relation interaction, relates subject;
  relation viewing sub interaction, relates viewer as subject;";

fn pages() -> fundamental_typeql_memory::MemoryTypedb {
    let database = database(PAGES);
    let mut write = database.begin(TransactionKind::Write).unwrap();
    write
        .query(
            r#"insert $p isa page, has page-id "p1"; $v isa viewing, links (viewer: $p);"#,
            &[],
        )
        .unwrap();
    write.commit().unwrap();
    database
}

#[test]
fn an_attribute_subtype_is_found_by_its_supertype() {
    let database = pages();

    let found = read(&database, "match $p isa page, has id $id;");

    assert_eq!(found.len(), 1);
    assert_eq!(
        found[0].get("id"),
        Some(&Concept::Attribute {
            label: "page-id".into(),
            value: text("p1")
        })
    );
}

#[test]
fn a_specialised_role_is_found_by_the_role_it_specialises() {
    let database = pages();

    let found = read(
        &database,
        "match $r isa interaction, links (subject: $who);",
    );

    assert_eq!(
        found[0].columns(),
        [
            (
                "r".to_owned(),
                Concept::Relation {
                    label: "viewing".into()
                }
            ),
            (
                "who".to_owned(),
                Concept::Entity {
                    label: "page".into()
                }
            ),
        ]
    );
}
