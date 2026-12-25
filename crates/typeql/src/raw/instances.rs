//! The instances a typed row reads as models: what each owns, and who plays a relation's
//! roles, read in a second query by the instances the first one answered.

use std::collections::HashMap;

use fundamental_core::model::typeql::{OwnedValues, RolePlayer, RolePlayers, Value, check_label};
use tracing::debug;

use crate::sealer::Sealer;
use crate::{Concept, Query, Row, TypeqlError, TypeqlResult, TypeqlTransaction};

/// How many instances one reading query names.
const BATCH: usize = 200;

/// What was read for one instance: its players' ids under their roles, and what it owns.
type Read = (Vec<(String, Value)>, Vec<(String, Value)>);

/// What was read for the instances of a query's rows, by the variable that holds each.
#[derive(Debug, Default)]
pub(crate) struct Instances {
    read: HashMap<(String, String), Read>,
    /// What opens the encrypted fields of the models read: the transaction's.
    sealer: Sealer,
}

impl Instances {
    /// The players and the attributes read for the `instance` that `variable` holds. The
    /// attributes open the ciphertext of the model's encrypted fields, as a repository's do.
    pub(crate) fn of(&self, variable: &str, instance: &str) -> (RolePlayers, OwnedValues) {
        let key = (variable.to_owned(), instance.to_owned());
        let (players, owned) = self.read.get(&key).cloned().unwrap_or_default();
        let owned = self.sealer.opening(OwnedValues::new(owned));
        (RolePlayers::new(players), owned)
    }

    /// Reads, inside `tx`, what the instances `rows` hold for each of `models` own and are
    /// played by: one query per model variable and [`BATCH`] instances.
    pub(crate) async fn load(
        tx: &TypeqlTransaction,
        rows: &[Row],
        models: &[(&'static str, &'static [RolePlayer])],
    ) -> TypeqlResult<Self> {
        let mut instances = Self {
            read: HashMap::new(),
            sealer: tx.sealer().clone(),
        };
        for (variable, players) in models {
            let wanted = held(rows, variable)?;
            for batch in wanted.chunks(BATCH) {
                let query = reading(batch, players)?;
                let read = tx.execute(&query).await?.into_rows();
                debug!(
                    variable,
                    instances = batch.len(),
                    rows = read.len(),
                    "instances of a typed row read"
                );
                instances.gather(variable, &read, players)?;
            }
        }
        Ok(instances)
    }

    /// Files each of `rows` under the instance it belongs to.
    fn gather(
        &mut self,
        variable: &str,
        rows: &[Row],
        players: &'static [RolePlayer],
    ) -> TypeqlResult<()> {
        for row in rows {
            let Some(Concept::Value(Value::String(instance))) = row.get("i0") else {
                return Err(unexpected("the id of the instance in every row"));
            };
            let Some(Concept::Attribute { label, value }) = row.get("a") else {
                return Err(unexpected("an attribute in every row"));
            };
            let key = (variable.to_owned(), instance.clone());
            let (played, owned) = self.read.entry(key).or_default();
            match part_of(row, players)? {
                None => owned.push((label.clone(), value.clone())),
                Some(player) => played.push((player.role.to_owned(), value.clone())),
            }
        }
        Ok(())
    }
}

fn unexpected(expected: &'static str) -> TypeqlError {
    TypeqlError::UnexpectedAnswer { expected }
}

/// The role whose player's id `row` holds, or `None` when it holds an attribute the instance
/// owns: part `0` is what it owns, part `n` the `n`th role.
fn part_of(row: &Row, players: &'static [RolePlayer]) -> TypeqlResult<Option<RolePlayer>> {
    if players.is_empty() {
        return Ok(None);
    }
    let Some(Concept::Value(Value::Integer(part))) = row.get("part") else {
        return Err(unexpected("a part of the instance in every row"));
    };
    match usize::try_from(*part) {
        Ok(0) => Ok(None),
        Ok(index) => players
            .get(index - 1)
            .copied()
            .map(Some)
            .ok_or_else(|| unexpected("a part the instance has")),
        Err(_) => Err(unexpected("a part the instance has")),
    }
}

/// The distinct instances `rows` hold for `variable`, in the order they first appear. A row
/// that leaves the variable unbound, or holds a value in it, names none.
fn held(rows: &[Row], variable: &str) -> TypeqlResult<Vec<String>> {
    let mut instances: Vec<String> = Vec::new();
    for row in rows {
        let Some(instance) = row.get(variable).and_then(Concept::instance) else {
            continue;
        };
        if !is_iid(instance) {
            return Err(unexpected("an instance named by its `iid`"));
        }
        if !instances.iter().any(|known| known == instance) {
            instances.push(instance.to_owned());
        }
    }
    Ok(instances)
}

/// Whether `instance` is an `iid` literal: `0x` and hexadecimal digits, and nothing else.
fn is_iid(instance: &str) -> bool {
    instance
        .strip_prefix("0x")
        .is_some_and(|digits| !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_hexdigit()))
}

/// The query that reads what the `instances` own, and who plays the roles of `players`.
fn reading(instances: &[String], players: &'static [RolePlayer]) -> TypeqlResult<Query> {
    let named = match instances {
        [only] => format!("$e iid {only};"),
        several => {
            let branches: Vec<String> = several
                .iter()
                .map(|instance| format!("{{ $e iid {instance}; }}"))
                .collect();
            format!("{};", branches.join(" or "))
        }
    };
    let (parts, columns) = if players.is_empty() {
        ("$e has $a;".to_owned(), "$i0, $a")
    } else {
        let mut branches = vec!["{ $e has $a; let $part = 0; }".to_owned()];
        // An abstract role has no player of its own, and TypeDB refuses a pattern on it.
        let playable = players.iter().enumerate().filter(|(_, p)| !p.is_abstract);
        for (index, player) in playable {
            let part = index + 1;
            branches.push(format!(
                "{{ $e links ({}: $p{part}); $p{part} has {} $a; let $part = {part}; }}",
                label(player.role)?,
                label(player.key)?
            ));
        }
        (format!("{};", branches.join(" or ")), "$i0, $part, $a")
    };
    Ok(Query::vetted(format!(
        "match\n  {named}\nmatch\n  {parts}\n  let $i0 = iid($e);\nselect {columns};"
    )))
}

/// `label`, when it can be written into a query.
fn label(label: &'static str) -> TypeqlResult<&'static str> {
    check_label(label).map_err(|refusal| TypeqlError::InvalidQuery {
        reason: format!("`{label}` cannot be a label: {refusal}"),
    })?;
    Ok(label)
}

#[cfg(test)]
mod tests {
    use super::*;

    const PLAYERS: &[RolePlayer] = &[
        RolePlayer {
            relation: "employment",
            role: "employee",
            entity: "person",
            key: "person-id",
            is_abstract: false,
        },
        RolePlayer {
            relation: "employment",
            role: "employer",
            entity: "company",
            key: "company-id",
            is_abstract: false,
        },
    ];

    fn row(columns: &[(&str, Concept)]) -> Row {
        Row::new(
            columns
                .iter()
                .map(|(name, concept)| ((*name).to_owned(), concept.clone()))
                .collect(),
        )
    }

    fn entity(instance: &str) -> Concept {
        Concept::Entity {
            label: "person".to_owned(),
            instance: instance.to_owned(),
        }
    }

    fn text(text: &str) -> Value {
        Value::String(text.to_owned())
    }

    fn read_row(instance: &str, part: Option<i64>, label: &str, value: Value) -> Row {
        let mut columns = vec![
            ("i0", Concept::Value(text(instance))),
            (
                "a",
                Concept::Attribute {
                    label: label.to_owned(),
                    value,
                },
            ),
        ];
        if let Some(part) = part {
            columns.push(("part", Concept::Value(Value::Integer(part))));
        }
        row(&columns)
    }

    #[test]
    fn one_entity_is_read_by_its_iid_alone() {
        let query = reading(&["0x1e00".to_owned()], &[]).expect("a query");
        assert_eq!(
            query.to_typeql(),
            "match\n  $e iid 0x1e00;\nmatch\n  $e has $a;\n  let $i0 = iid($e);\nselect $i0, $a;"
        );
        typeql::parse_query(query.body()).expect("the grammar accepts it");
    }

    #[test]
    fn several_relations_are_read_with_the_player_of_each_role() {
        let instances = ["0x1f00".to_owned(), "0x1f01".to_owned()];
        let query = reading(&instances, PLAYERS).expect("a query");
        assert_eq!(
            query.to_typeql(),
            "match\n  { $e iid 0x1f00; } or { $e iid 0x1f01; };\nmatch\n  \
             { $e has $a; let $part = 0; } or \
             { $e links (employee: $p1); $p1 has person-id $a; let $part = 1; } or \
             { $e links (employer: $p2); $p2 has company-id $a; let $part = 2; };\n  \
             let $i0 = iid($e);\nselect $i0, $part, $a;"
        );
        typeql::parse_query(query.body()).expect("the grammar accepts it");
    }

    #[test]
    fn the_instances_of_a_variable_are_named_once_in_first_seen_order() {
        let rows = [
            row(&[("p", entity("0x2"))]),
            row(&[("p", Concept::None)]),
            row(&[("p", entity("0x1"))]),
            row(&[("p", entity("0x2"))]),
        ];
        assert_eq!(held(&rows, "p").expect("held"), ["0x2", "0x1"]);
        assert!(held(&rows, "q").expect("held").is_empty());
    }

    #[test]
    fn an_instance_token_that_is_no_iid_is_never_written_into_a_query() {
        for hostile in ["0x", "1e00", "0x1e; delete $e", "0xZZ"] {
            let refused = held(&[row(&[("p", entity(hostile))])], "p").expect_err("refused");
            assert!(
                matches!(refused, TypeqlError::UnexpectedAnswer { .. }),
                "{refused:?}"
            );
        }
    }

    #[test]
    fn what_was_read_is_filed_under_its_instance_and_its_part() {
        let mut instances = Instances::default();
        let rows = [
            read_row("0x1f00", Some(0), "since", Value::Integer(1843)),
            read_row("0x1f00", Some(2), "company-id", text("acme")),
            read_row("0x1f01", Some(1), "person-id", text("bob")),
        ];
        instances.gather("e", &rows, PLAYERS).expect("gathered");

        let (players, owned) = instances.of("e", "0x1f00");
        assert_eq!(
            players,
            RolePlayers::new(vec![("employer".to_owned(), text("acme"))])
        );
        assert_eq!(
            owned,
            OwnedValues::new(vec![("since".to_owned(), Value::Integer(1843))])
        );
        assert_eq!(instances.of("e", "0x9"), Default::default());
        assert_eq!(instances.of("other", "0x1f00"), Default::default());
    }

    #[test]
    fn a_row_with_no_id_no_attribute_or_no_part_is_an_unexpected_answer() {
        let cases = [
            row(&[("a", Concept::Value(Value::Integer(1)))]),
            row(&[("i0", Concept::Value(text("0x1")))]),
            read_row("0x1", None, "since", Value::Integer(1)),
            read_row("0x1", Some(7), "since", Value::Integer(1)),
        ];
        for case in cases {
            let refused = Instances::default()
                .gather("e", &[case], PLAYERS)
                .expect_err("refused");
            assert!(
                matches!(refused, TypeqlError::UnexpectedAnswer { .. }),
                "{refused:?}"
            );
        }
    }
}
