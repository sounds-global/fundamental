//! What TypeDB's grammar says of a query or a function, while the crate compiles.

use typeql::Variable;
use typeql::query::QueryStructure;
use typeql::query::stage::{Operator, Stage};
use typeql::schema::definable::function::{ReturnReduction, ReturnStatement};

/// What a function's `return` hands back.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Returned {
    /// Whether it returns every match (`return { … };`) and not one.
    pub(crate) stream: bool,
    /// How many values each answer holds.
    pub(crate) answers: usize,
}

/// The variables the rows of the query `text` hold, in the order written: those of its last
/// `select` or `reduce`, when no later stage adds or removes one. `None` when the query has
/// no such stage, so its rows hold whatever its patterns bind.
///
/// # Errors
/// The grammar's own message when `text` is not TypeQL, and a pointer to migrations when it
/// is a schema query.
pub(crate) fn selection(text: &str) -> Result<Option<Vec<String>>, String> {
    let query = typeql::parse_query(text).map_err(|error| not_typeql(&error))?;
    let pipeline = match query.into_structure() {
        QueryStructure::Pipeline(pipeline) => pipeline,
        QueryStructure::Schema(_) => {
            return Err(
                "a schema query is not run from code: `define`, `redefine` and `undefine` \
                 belong to migrations, which `TypeqlSchema` generates from the models"
                    .to_owned(),
            );
        }
    };
    let mut selected = None;
    for stage in &pipeline.stages {
        selected = match stage {
            Stage::Operator(Operator::Select(select)) => names(select.variables.iter()),
            Stage::Operator(Operator::Reduce(reduce)) => names(
                reduce
                    .reduce_assignments
                    .iter()
                    .map(|assigned| &assigned.variable)
                    .chain(reduce.groupby.iter().flatten()),
            ),
            Stage::Operator(_) => selected,
            _ => None,
        };
    }
    Ok(selected)
}

/// What the function defined by `text` returns.
///
/// # Errors
/// The grammar's own message when `text` is no function definition.
pub(crate) fn returned(text: &str) -> Result<Returned, String> {
    let function = typeql::parse_definition_function(text).map_err(|error| not_typeql(&error))?;
    let (stream, answers) = match &function.block.return_stmt {
        ReturnStatement::Stream(stream) => (true, stream.vars.len()),
        ReturnStatement::Single(single) => (false, single.vars.len()),
        ReturnStatement::Reduce(ReturnReduction::Check(_)) => (false, 1),
        ReturnStatement::Reduce(ReturnReduction::Value(reducers, _)) => (false, reducers.len()),
    };
    Ok(Returned { stream, answers })
}

fn not_typeql(error: &typeql::Error) -> String {
    format!("this is not TypeQL: {error}")
}

/// The names of `variables`, or `None` when one has none.
fn names<'a>(variables: impl Iterator<Item = &'a Variable>) -> Option<Vec<String>> {
    variables
        .map(|variable| variable.name().map(str::to_owned))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn selected(text: &str) -> Option<Vec<String>> {
        selection(text).expect("TypeQL")
    }

    #[test]
    fn the_last_select_names_the_variables_of_the_rows() {
        assert_eq!(
            selected("match $p isa person, has name $n; select $p, $n; sort $n; limit 3;"),
            Some(vec!["p".to_owned(), "n".to_owned()])
        );
        assert_eq!(
            selected("match $p isa person; select $p; match $p has name $n; select $n;"),
            Some(vec!["n".to_owned()])
        );
    }

    #[test]
    fn a_reduce_names_what_it_assigns_and_then_what_it_groups_by() {
        assert_eq!(
            selected("match $p isa person, has name $n; reduce $c = count groupby $n;"),
            Some(vec!["c".to_owned(), "n".to_owned()])
        );
    }

    #[test]
    fn a_query_whose_rows_are_not_fixed_by_a_select_names_none() {
        for text in [
            "match $p isa person;",
            "match $p isa person; select $p; match $p has name $n;",
            "match $p isa person; select $p; insert $p has name \"Ada\";",
            "match $p isa person; select $p; fetch { \"p\": { $p.* } };",
        ] {
            assert_eq!(selected(text), None, "{text}");
        }
    }

    #[test]
    fn text_that_is_not_typeql_is_refused_with_the_parsers_message() {
        let refused = selection("match $p isa;").expect_err("refused");
        assert!(refused.starts_with("this is not TypeQL: "), "{refused}");
        assert!(refused.contains("syntax error"), "{refused}");
    }

    #[test]
    fn a_schema_query_is_refused_with_a_pointer_to_migrations() {
        let refused = selection("define entity person;").expect_err("refused");
        assert!(refused.contains("migrations"), "{refused}");
    }

    #[test]
    fn a_functions_return_is_a_stream_one_answer_a_check_or_a_reduction() {
        let of = |ending: &str| {
            returned(&format!(
                "fun f($x: string) -> {{ person }}:\nmatch $p isa person, has name $n;\n{ending}"
            ))
            .expect("a function")
        };
        let returned = |stream, answers| Returned { stream, answers };
        assert_eq!(of("return { $p, $n };"), returned(true, 2));
        assert_eq!(of("return first $p;"), returned(false, 1));
        assert_eq!(of("return check;"), returned(false, 1));
        assert_eq!(of("return count, count($n);"), returned(false, 2));
    }
}
