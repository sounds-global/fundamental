//! [`role_stubs`]: the relation types a model's `plays` names, declared just enough to exist.

use fundamental_core::model::typeql::Plays;

/// One `relation <label>, relates <role>, …;` statement for each relation `plays` names and
/// `declared` does not: what TypeDB needs to exist before a type may play those roles.
///
/// A `define` only adds, so the statement changes nothing of a relation that is already
/// defined, and the relation's own `define` later adds the rest to it: its supertype, what
/// each role specialises, the cardinalities and what it owns. The relations come in the order
/// `plays` first names them, each with its roles in that order.
pub(crate) fn role_stubs(plays: &[Plays], declared: &[&str]) -> Vec<String> {
    let mut relations: Vec<(&str, Vec<&str>)> = Vec::new();
    for played in plays {
        if declared.contains(&played.relation) {
            continue;
        }
        let known = relations
            .iter_mut()
            .find(|(relation, _)| *relation == played.relation);
        match known {
            Some((_, roles)) if roles.contains(&played.role) => {}
            Some((_, roles)) => roles.push(played.role),
            None => relations.push((played.relation, vec![played.role])),
        }
    }
    relations
        .into_iter()
        .map(|(relation, roles)| {
            let relates: Vec<String> = roles
                .into_iter()
                .map(|role| format!("relates {role}"))
                .collect();
            format!("relation {relation}, {};", relates.join(", "))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn plays(relation: &'static str, role: &'static str) -> Plays {
        Plays { relation, role }
    }

    #[test]
    fn each_relation_is_declared_once_with_every_role_played_in_it() {
        let stubs = role_stubs(
            &[
                plays("employment", "employee"),
                plays("marriage", "spouses"),
                plays("employment", "witnesses"),
                plays("employment", "employee"),
            ],
            &[],
        );
        assert_eq!(
            stubs,
            [
                "relation employment, relates employee, relates witnesses;",
                "relation marriage, relates spouses;",
            ]
        );
        for stub in &stubs {
            let parsed = typeql::parse_query(&format!("define {stub}"));
            assert!(parsed.is_ok(), "{stub}: {parsed:?}");
        }
    }

    #[test]
    fn a_relation_that_is_declared_in_full_gets_no_stub() {
        let stubs = role_stubs(
            &[
                plays("employment", "employee"),
                plays("marriage", "spouses"),
            ],
            &["employment"],
        );
        assert_eq!(stubs, ["relation marriage, relates spouses;"]);
    }

    #[test]
    fn a_type_that_plays_nothing_needs_nothing() {
        assert!(role_stubs(&[], &[]).is_empty());
    }
}
