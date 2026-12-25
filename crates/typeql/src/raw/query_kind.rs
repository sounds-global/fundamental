//! Which kind of transaction a query needs, read from its stages.

use typeql::query::QueryStructure;
use typeql::query::stage::Stage;

use crate::{Query, TransactionKind, TypeqlError, TypeqlResult};

/// The transaction `query` runs in: a write one when any stage inserts, puts, updates or
/// deletes, a read one otherwise.
///
/// # Errors
/// [`TypeqlError::SchemaQuery`] for a `define`, `redefine` or `undefine`, and
/// [`TypeqlError::InvalidQuery`] for text the TypeQL grammar refuses.
pub(crate) fn kind_of(query: &Query) -> TypeqlResult<TransactionKind> {
    let parsed =
        typeql::parse_query(&query.to_typeql()).map_err(|error| TypeqlError::InvalidQuery {
            reason: error.to_string(),
        })?;
    match parsed.into_structure() {
        QueryStructure::Schema(_) => Err(TypeqlError::SchemaQuery),
        QueryStructure::Pipeline(pipeline) => {
            let writes = pipeline.stages.iter().any(|stage| {
                matches!(
                    stage,
                    Stage::Insert(_) | Stage::Put(_) | Stage::Update(_) | Stage::Delete(_)
                )
            });
            Ok(if writes {
                TransactionKind::Write
            } else {
                TransactionKind::Read
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use fundamental_core::Error as _;
    use fundamental_core::model::typeql::Value;

    use super::*;

    fn kind(text: &str) -> TypeqlResult<TransactionKind> {
        kind_of(&Query::new(text))
    }

    #[test]
    fn a_query_that_only_matches_fetches_or_reduces_is_read() {
        for text in [
            "match $p isa person;",
            "match $p isa person, has name $n; select $n; sort $n; limit 3;",
            "match $p isa person; reduce $c = count;",
            "match $p isa person; fetch { \"name\": $p.name };",
        ] {
            assert_eq!(kind(text).expect("read"), TransactionKind::Read, "{text}");
        }
    }

    #[test]
    fn a_query_with_a_writing_stage_anywhere_is_a_write() {
        for text in [
            "insert $p isa person;",
            "match $p isa person; delete $p;",
            "match $p isa person; update $p has name \"Ada\";",
            "put $p isa person, has name \"Ada\";",
            "match $p isa person; insert $p has name \"Ada\"; select $p;",
        ] {
            assert_eq!(kind(text).expect("write"), TransactionKind::Write, "{text}");
        }
    }

    #[test]
    fn the_bound_values_are_declared_before_the_kind_is_read() {
        let query = Query::new("match $p isa person, has name == $n; delete $p;")
            .bind("n", Value::String("Ada".to_owned()));
        assert_eq!(kind_of(&query).expect("write"), TransactionKind::Write);
    }

    #[test]
    fn a_schema_query_is_refused_with_a_pointer_to_migrations() {
        for text in [
            "define entity person;",
            "undefine person;",
            "redefine person owns name @card(0..2);",
        ] {
            let refused = kind(text).expect_err("refused");
            assert!(matches!(refused, TypeqlError::SchemaQuery), "{refused:?}");
            assert_eq!(refused.error_code(), "TYPEQL_020");
            let pointer = refused.developer_message().unwrap_or_default();
            assert!(pointer.contains("migration"), "{pointer}");
        }
    }

    #[test]
    fn text_that_is_not_typeql_is_an_invalid_query() {
        let refused = kind("match $p isa;").expect_err("refused");
        assert_eq!(refused.error_code(), "TYPEQL_021");
    }
}
