//! What TypeDB's grammar says of a query or a function, while the crate compiles.

use fundamental_typeql_check::{check_function, check_query};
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
/// The grammar's own message when `text` is not TypeQL, a pointer to migrations when it is a
/// schema query, and what to write instead when it compares two literals: the refusal of
/// [`check_query`], which a transaction makes too of a query built by hand.
pub(crate) fn selection(text: &str) -> Result<Option<Vec<String>>, String> {
    let query = typeql::parse_query(text).map_err(|error| not_typeql(&error))?;
    let QueryStructure::Pipeline(pipeline) = &query.structure else {
        return Err(
            "a schema query is not run from code: `define`, `redefine` and `undefine` \
             belong to migrations, which `TypeqlSchema` generates from the models"
                .to_owned(),
        );
    };
    check_query(&query.structure)?;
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
/// The grammar's own message when `text` is no function definition, and what to write instead
/// when its body compares two literals: the refusal of [`check_function`].
pub(crate) fn returned(text: &str) -> Result<Returned, String> {
    let function = typeql::parse_definition_function(text).map_err(|error| not_typeql(&error))?;
    check_function(&function)?;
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
    fn a_comparison_of_two_literals_is_refused_with_what_to_write_instead() {
        let refused = selection("match $p isa person; 1 == 0;").expect_err("refused");
        assert_eq!(
            refused,
            "`1 == 0` compares two constants, and that crashes TypeDB 3.15.0: its planner \
             panics on a comparison of two literals, which ends a server. Bind one side to a \
             variable with `let`, as in `let $x = 1; $x == 0;`, or drop the statement"
        );
    }

    #[test]
    fn a_comparison_with_a_bound_value_on_a_side_is_kept() {
        for text in ["match $bound_0 == $bound_1;", "match $bound_0 == 1;"] {
            assert_eq!(selection(text), Ok(None), "{text}");
        }
    }

    #[test]
    fn two_literals_compared_in_a_function_of_the_preamble_are_refused() {
        let refused = selection(
            "with fun f() -> integer: match 1 == 1; let $x = 1; return first $x; \
             match let $y = f();",
        )
        .expect_err("refused");
        assert!(refused.contains("compares two constants"), "{refused}");
    }
    #[test]
    fn a_function_whose_body_compares_two_literals_is_refused() {
        let of = |body: &str| returned(&format!("fun f($a: integer) -> integer:\n{body}"));
        let refused = of("match not { 1 == 0; }; return first $a;").expect_err("refused");
        assert!(
            refused.contains("`1 == 0` compares two constants"),
            "{refused}"
        );
        let kept = Returned {
            stream: false,
            answers: 1,
        };
        assert_eq!(of("match $a == 1; return first $a;"), Ok(kept));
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
