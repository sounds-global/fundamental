//! What TypeDB's grammar says of a query or a function, while the crate compiles.

use typeql::Variable;
use typeql::expression::Expression;
use typeql::pattern::Pattern;
use typeql::query::QueryStructure;
use typeql::query::stage::fetch::{
    FetchList, FetchObject, FetchObjectBody, FetchSingle, FetchSome, FetchStream,
};
use typeql::query::stage::{Operator, Stage};
use typeql::schema::definable::function::{ReturnReduction, ReturnStatement};
use typeql::statement::Statement;
use typeql::statement::comparison::ComparisonStatement;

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
/// schema query, and what to write instead when it compares two literals.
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
    for preamble in &pipeline.preambles {
        no_two_literals_compared(&preamble.function.block.stages)?;
    }
    no_two_literals_compared(&pipeline.stages)?;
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
/// when its body compares two literals.
pub(crate) fn returned(text: &str) -> Result<Returned, String> {
    let function = typeql::parse_definition_function(text).map_err(|error| not_typeql(&error))?;
    no_two_literals_compared(&function.block.stages)?;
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

/// Refuses a comparison of two literals in a pattern of `stages`, at any depth: in a `not`, a
/// `try`, a branch of an `or`, a subquery of a `fetch`.
///
/// TypeDB 3.15.0's planner panics on one (`assertion failed: num_input_variables > 0`), which
/// ends a server. Only two bare literals do it: with a variable on a side, a value bound by
/// `given` or a function's argument included, or an expression on a side (`(1) == 1`,
/// `1 + 1 == 2`), the comparison is answered. A write stage refuses a comparison by itself.
fn no_two_literals_compared(stages: &[Stage]) -> Result<(), String> {
    stages.iter().try_for_each(|stage| match stage {
        Stage::Match(matched) => no_literals_in_patterns(&matched.patterns),
        Stage::Fetch(fetch) => no_literals_in_fetch(&fetch.object),
        _ => Ok(()),
    })
}

fn no_literals_in_patterns(patterns: &[Pattern]) -> Result<(), String> {
    patterns.iter().try_for_each(|pattern| match pattern {
        Pattern::Conjunction(all) => no_literals_in_patterns(&all.patterns),
        Pattern::Disjunction(any) => any
            .branches
            .iter()
            .try_for_each(|branch| no_literals_in_patterns(branch)),
        Pattern::Negation(none) => no_literals_in_patterns(&none.patterns),
        Pattern::Optional(tried) => no_literals_in_patterns(&tried.patterns),
        Pattern::Statement(Statement::Comparison(compared)) => not_two_literals(compared),
        Pattern::Statement(_) => Ok(()),
    })
}

fn no_literals_in_fetch(object: &FetchObject) -> Result<(), String> {
    let FetchObjectBody::Entries(entries) = &object.body else {
        return Ok(());
    };
    entries.iter().try_for_each(|entry| match &entry.value {
        FetchSome::Object(inner) => no_literals_in_fetch(inner),
        FetchSome::List(list) => no_literals_in_list(list),
        FetchSome::Single(FetchSingle::FunctionBlock(block)) => {
            no_two_literals_compared(&block.stages)
        }
        FetchSome::Single(_) => Ok(()),
    })
}

fn no_literals_in_list(list: &FetchList) -> Result<(), String> {
    match &list.stream {
        FetchStream::SubQueryFetch(stages) => no_two_literals_compared(stages),
        FetchStream::SubQueryFunctionBlock(block) => no_two_literals_compared(&block.stages),
        FetchStream::Attribute(_) | FetchStream::Function(_) => Ok(()),
    }
}

fn not_two_literals(compared: &ComparisonStatement) -> Result<(), String> {
    match (&compared.lhs, &compared.comparison.rhs) {
        (Expression::Value(_), Expression::Value(_)) => Err(format!(
            "`{compared}` compares two constants, and that crashes TypeDB 3.15.0: its planner \
             panics on a comparison of two literals, which ends a server. Bind one side to a \
             variable with `let`, as in `let $x = 1; $x == 0;`, or drop the statement"
        )),
        _ => Ok(()),
    }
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
    fn two_literals_are_refused_with_every_comparator_and_of_every_kind() {
        for compared in [
            "1 == 1",
            "1 != 0",
            "1 < 2",
            "1 <= 2",
            "1 > 2",
            "1 >= 2",
            "\"a\" like \"a\"",
            "\"ab\" contains \"a\"",
            "true == true",
            "1.5 == 1.5",
            "-1 == -1",
            "2024-01-01 == 2024-01-01",
        ] {
            let refused = selection(&format!("match {compared};")).expect_err(compared);
            assert!(refused.contains("compares two constants"), "{refused}");
        }
    }

    #[test]
    fn two_literals_are_refused_wherever_a_pattern_stands() {
        for text in [
            "match let $x = 1; 1 == 1;",
            "match $p isa person; match 1 == 1;",
            "match $p isa person; { 1 == 1; };",
            "match $p isa person; not { 1 == 0; };",
            "match $p isa person; { $p has age $a; } or { 1 == 0; };",
            "match $p isa person; try { $p has age $a; 1 == 1; };",
            "match $p isa person; not { { 1 == 1; } or { try { 1 == 0; }; }; };",
            "match $p isa person; fetch { \"x\": [ match 1 == 1; fetch { \"n\": $p.name }; ] };",
            "match $p isa person; fetch { \"o\": { \"x\": [ match 1 == 1; return { $p }; ] } };",
            "match $p isa person; fetch { \"x\": ( match 1 == 1; return first $p; ) };",
            "with fun f() -> integer: match 1 == 1; let $x = 1; return first $x; \
             match let $y = f();",
        ] {
            let refused = selection(text).expect_err(text);
            assert!(
                refused.contains("compares two constants"),
                "{text}: {refused}"
            );
        }
    }

    #[test]
    fn a_comparison_with_a_variable_or_an_expression_on_a_side_is_kept() {
        for text in [
            "match let $x = 1; $x == 0;",
            "match let $x = 1; 1 == $x;",
            "match $bound_0 == $bound_1;",
            "match $bound_0 == 1;",
            "match (1) == 1;",
            "match 1 == 1 + 1;",
            "match abs(1) == 1;",
            "match $p isa person, has age == 36;",
            "match $p isa person, has age > 1 + 1; not { $p has name $n; $n == \"Ada\"; };",
        ] {
            assert_eq!(selection(text), Ok(None), "{text}");
        }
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
