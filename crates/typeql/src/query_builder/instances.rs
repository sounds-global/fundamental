//! The rows of a typed query, read back into what each selected instance owns.

use std::collections::HashMap;

use fundamental_core::model::typeql::{OwnedValues, RolePlayer, RolePlayers, Value};

use super::plan::{ATTRIBUTE, PART, Part, TYPE};
use crate::{Concept, Row, TypeqlError, TypeqlResult};

/// What was read for one instance: its players' ids under their roles, and what it owns.
type Read = (Vec<(String, Value)>, Vec<(String, Value)>);

/// The parts read for a selection whose models' roles are `players`, in slot order: what
/// each instance owns, then the players of each of its roles.
pub(crate) fn parts(players: &[&'static [RolePlayer]]) -> Vec<Part> {
    let mut parts = Vec::new();
    for (slot, roles) in players.iter().enumerate() {
        parts.push(Part { slot, player: None });
        parts.extend(roles.iter().map(|player| Part {
            slot,
            player: Some(*player),
        }));
    }
    parts
}

/// What `rows` hold for each selection of `slots` instances, in the order each first appears.
pub(crate) fn selections(
    rows: &[Row],
    parts: &[Part],
    slots: usize,
) -> TypeqlResult<Vec<Vec<(RolePlayers, OwnedValues)>>> {
    let read = grouped(rows, parts, slots)?;
    Ok(read.into_iter().map(|(_, read)| instances(read)).collect())
}

/// What `rows` hold for each root instance of a query that selects it alone and reads its
/// exact type: the label of that type, then what was read for the instance, in the order each
/// first appears.
pub(crate) fn typed_instances(
    rows: &[Row],
    parts: &[Part],
) -> TypeqlResult<Vec<(String, RolePlayers, OwnedValues)>> {
    grouped(rows, parts, 1)?
        .into_iter()
        .map(|(label, read)| {
            let label = label.ok_or(TypeqlError::UnexpectedAnswer {
                expected: "the exact type of the instance in every row",
            })?;
            let (players, owned) = read.into_iter().next().unwrap_or_default();
            Ok((label, RolePlayers::new(players), OwnedValues::new(owned)))
        })
        .collect()
}

/// The rows of each selection of `slots` instances, in the order each first appears, with the
/// label of the root's exact type when the rows hold it.
fn grouped(
    rows: &[Row],
    parts: &[Part],
    slots: usize,
) -> TypeqlResult<Vec<(Option<String>, Vec<Read>)>> {
    let mut index: HashMap<String, usize> = HashMap::new();
    let mut read: Vec<(Option<String>, Vec<Read>)> = Vec::new();
    for row in rows {
        let at = *index.entry(identity(row, slots)?).or_insert_with(|| {
            let label = row.get(TYPE).and_then(Concept::label).map(str::to_owned);
            read.push((label, vec![Read::default(); slots]));
            read.len() - 1
        });
        let part = part_of(row, parts)?;
        let (label, value) = attribute_of(row)?;
        let (players, owned) = &mut read[at].1[part.slot];
        match part.player {
            Some(player) => players.push((player.role.to_owned(), value)),
            None => owned.push((label, value)),
        }
    }
    Ok(read)
}

/// What was read for one selection, as each model takes it.
fn instances(read: Vec<Read>) -> Vec<(RolePlayers, OwnedValues)> {
    read.into_iter()
        .map(|(players, owned)| (RolePlayers::new(players), OwnedValues::new(owned)))
        .collect()
}

/// The identity of the selection `row` belongs to: the id of each selected instance.
fn identity(row: &Row, slots: usize) -> TypeqlResult<String> {
    let mut identity = String::new();
    for slot in 0..slots {
        match row.get(&format!("i{slot}")) {
            Some(Concept::Value(Value::String(iid))) => {
                identity.push_str(iid);
                identity.push('/');
            }
            _ => {
                return Err(TypeqlError::UnexpectedAnswer {
                    expected: "the id of every selected instance in every row",
                });
            }
        }
    }
    Ok(identity)
}

/// The part `row`'s attribute belongs to: the only one, or the one the row names.
fn part_of<'p>(row: &Row, parts: &'p [Part]) -> TypeqlResult<&'p Part> {
    let named = match (parts, row.get(PART)) {
        ([only], _) => Some(only),
        (parts, Some(Concept::Value(Value::Integer(index)))) => usize::try_from(*index)
            .ok()
            .and_then(|index| parts.get(index)),
        _ => None,
    };
    named.ok_or(TypeqlError::UnexpectedAnswer {
        expected: "a part of the selection in every row",
    })
}

/// The attribute `row` holds, as the label and value a model takes.
fn attribute_of(row: &Row) -> TypeqlResult<(String, Value)> {
    match row.get(ATTRIBUTE) {
        Some(Concept::Attribute { label, value }) => Ok((label.clone(), value.clone())),
        _ => Err(TypeqlError::UnexpectedAnswer {
            expected: "an attribute in every row",
        }),
    }
}

/// The value `variable` holds in `row`, or `None` when the answer left it unbound.
pub(crate) fn value_of(row: &Row, variable: &str) -> TypeqlResult<Option<Value>> {
    match row.get(variable) {
        Some(Concept::None) => Ok(None),
        Some(concept) => concept
            .value()
            .cloned()
            .map(Some)
            .ok_or(TypeqlError::UnexpectedAnswer {
                expected: "a value where one was reduced or grouped by",
            }),
        None => Err(TypeqlError::UnexpectedAnswer {
            expected: "the reduced and the grouping variables in every row",
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const EMPLOYEE: RolePlayer = RolePlayer {
        role: "employee",
        relation: "employment",
        is_abstract: false,
        entity: "person",
        key: "person-id",
    };

    fn iid(iid: &str) -> Concept {
        Concept::Value(Value::String(iid.to_owned()))
    }

    fn attribute(label: &str, value: Value) -> Concept {
        Concept::Attribute {
            label: label.to_owned(),
            value,
        }
    }

    fn row(columns: &[(&str, Concept)]) -> Row {
        Row::new(
            columns
                .iter()
                .map(|(name, concept)| ((*name).to_owned(), concept.clone()))
                .collect(),
        )
    }

    #[test]
    fn an_entity_is_one_part_and_a_relation_one_more_for_each_role() {
        let parts = parts(&[&[], &[EMPLOYEE]]);
        assert_eq!(
            parts,
            [
                Part {
                    slot: 0,
                    player: None
                },
                Part {
                    slot: 1,
                    player: None
                },
                Part {
                    slot: 1,
                    player: Some(EMPLOYEE)
                },
            ]
        );
    }

    #[test]
    fn rows_of_one_instance_gather_under_its_id_in_first_seen_order() {
        let parts = parts(&[&[]]);
        let rows = [
            row(&[("i0", iid("0x2")), ("a", attribute("n", Value::Integer(2)))]),
            row(&[("i0", iid("0x1")), ("a", attribute("n", Value::Integer(1)))]),
            row(&[("i0", iid("0x2")), ("a", attribute("m", Value::Integer(3)))]),
        ];
        let read = selections(&rows, &parts, 1).expect("read");
        assert_eq!(read.len(), 2);
        assert_eq!(
            read[0][0].1,
            OwnedValues::new(vec![
                ("n".to_owned(), Value::Integer(2)),
                ("m".to_owned(), Value::Integer(3)),
            ])
        );
        assert_eq!(
            read[1][0].1,
            OwnedValues::new(vec![("n".to_owned(), Value::Integer(1))])
        );
    }

    #[test]
    fn a_rows_part_says_whose_attribute_or_which_roles_player_it_holds() {
        let parts = parts(&[&[], &[EMPLOYEE]]);
        let ids = [("i0", iid("0x1")), ("i1", iid("0x9"))];
        let with = |part: i64, concept: Concept| {
            let mut columns = ids.to_vec();
            columns.push(("part", Concept::Value(Value::Integer(part))));
            columns.push(("a", concept));
            row(&columns)
        };
        let rows = [
            with(2, attribute("person-id", Value::String("ada".to_owned()))),
            with(1, attribute("since", Value::Integer(2020))),
            with(0, attribute("person-id", Value::String("ada".to_owned()))),
        ];
        let read = selections(&rows, &parts, 2).expect("read");
        let (players, owned) = &read[0][1];
        assert_eq!(
            players,
            &RolePlayers::new(vec![(
                "employee".to_owned(),
                Value::String("ada".to_owned())
            )])
        );
        assert_eq!(
            owned,
            &OwnedValues::new(vec![("since".to_owned(), Value::Integer(2020))])
        );
    }

    #[test]
    fn a_row_with_no_id_no_part_or_no_attribute_is_an_unexpected_answer() {
        let one = parts(&[&[]]);
        let two = parts(&[&[], &[]]);
        let name = attribute("n", Value::Integer(1));
        let cases: [(&[Part], usize, Row); 4] = [
            (&one, 1, row(&[("a", name.clone())])),
            (&one, 1, row(&[("i0", iid("0x1"))])),
            (
                &two,
                2,
                row(&[("i0", iid("0x1")), ("i1", iid("0x2")), ("a", name.clone())]),
            ),
            (
                &two,
                1,
                row(&[
                    ("i0", iid("0x1")),
                    ("part", Concept::Value(Value::Integer(7))),
                    ("a", name),
                ]),
            ),
        ];
        for (parts, slots, row) in cases {
            let refused = selections(&[row], parts, slots).expect_err("refused");
            assert!(
                matches!(refused, TypeqlError::UnexpectedAnswer { .. }),
                "{refused:?}"
            );
        }
    }

    #[test]
    fn a_typed_read_names_the_exact_type_of_each_instance() {
        let parts = parts(&[&[]]);
        let of = |iid_: &str, label: &str, value: i64| {
            row(&[
                ("i0", iid(iid_)),
                ("a", attribute("n", Value::Integer(value))),
                (
                    "t",
                    Concept::Type {
                        label: label.to_owned(),
                    },
                ),
            ])
        };
        let rows = [
            of("0x1", "post", 1),
            of("0x2", "page", 2),
            of("0x1", "post", 3),
        ];
        let read = typed_instances(&rows, &parts).expect("read");
        let labels: Vec<&str> = read.iter().map(|(label, ..)| label.as_str()).collect();
        assert_eq!(labels, ["post", "page"]);
        assert_eq!(
            read[0].2,
            OwnedValues::new(vec![
                ("n".to_owned(), Value::Integer(1)),
                ("n".to_owned(), Value::Integer(3)),
            ])
        );
    }

    #[test]
    fn a_typed_read_of_rows_with_no_type_is_an_unexpected_answer() {
        let parts = parts(&[&[]]);
        let rows = [row(&[
            ("i0", iid("0x1")),
            ("a", attribute("n", Value::Integer(1))),
        ])];
        let refused = typed_instances(&rows, &parts).expect_err("refused");
        assert!(
            matches!(refused, TypeqlError::UnexpectedAnswer { .. }),
            "{refused:?}"
        );
    }

    #[test]
    fn an_unbound_variable_holds_no_value_and_a_missing_one_is_refused() {
        let answered = row(&[
            ("n", Concept::Value(Value::Integer(2))),
            ("g", Concept::None),
        ]);
        assert_eq!(
            value_of(&answered, "n").expect("read"),
            Some(Value::Integer(2))
        );
        assert_eq!(value_of(&answered, "g").expect("read"), None);
        assert!(value_of(&answered, "x").is_err());
    }
}
