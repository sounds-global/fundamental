//! [`check_query`]: the check of one query.

use typeql::query::QueryStructure;
use typeql::query::schema::SchemaQuery;
use typeql::schema::definable::Definable;

use crate::check_function;
use crate::walk::no_two_literals_compared;

/// Refuses the query of `structure` when a pattern of it compares two literals: in a stage of
/// its pipeline, in a function of its `with` preamble, or, for a `define` or a `redefine`, in
/// the body of a function it declares.
///
/// # Errors
/// What is wrong with the comparison, why, and what to write instead.
pub fn check_query(structure: &QueryStructure) -> Result<(), String> {
    match structure {
        QueryStructure::Pipeline(pipeline) => {
            for preamble in &pipeline.preambles {
                check_function(&preamble.function)?;
            }
            no_two_literals_compared(&pipeline.stages)
        }
        QueryStructure::Schema(SchemaQuery::Define(define)) => declared(&define.definables),
        QueryStructure::Schema(SchemaQuery::Redefine(redefine)) => declared(&redefine.definables),
        QueryStructure::Schema(SchemaQuery::Undefine(_)) => Ok(()),
    }
}

fn declared(definables: &[Definable]) -> Result<(), String> {
    definables.iter().try_for_each(|definable| match definable {
        Definable::Function(function) => check_function(function),
        _ => Ok(()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn checked(text: &str) -> Result<(), String> {
        check_query(&typeql::parse_query(text).expect("TypeQL").structure)
    }

    #[test]
    fn a_comparison_of_two_literals_is_refused_with_what_to_write_instead() {
        assert_eq!(
            checked("match $p isa person; 1 == 0;"),
            Err(
                "`1 == 0` compares two constants, and that crashes TypeDB 3.15.0: its planner \
                 panics on a comparison of two literals, which ends a server. Bind one side to \
                 a variable with `let`, as in `let $x = 1; $x == 0;`, or drop the statement"
                    .to_owned()
            )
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
            let refused = checked(&format!("match {compared};")).expect_err(compared);
            assert!(refused.contains("compares two constants"), "{refused}");
        }
    }

    #[test]
    fn two_literals_are_refused_wherever_a_pattern_stands() {
        for text in [
            "match let $x = 1; 1 == 1;",
            "match $p isa person; match 1 == 1;",
            "given $a: integer;\nmatch $p isa person; 1 == 1;",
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
            let refused = checked(text).expect_err(text);
            assert!(
                refused.contains("compares two constants"),
                "{text}: {refused}"
            );
        }
    }

    #[test]
    fn a_function_a_schema_query_declares_is_read_too() {
        let function = "fun f() -> integer: match 1 == 1; let $x = 1; return first $x;";
        for text in [
            format!("define entity person; {function}"),
            format!("redefine {function}"),
        ] {
            let refused = checked(&text).expect_err(&text);
            assert!(
                refused.contains("`1 == 1` compares two constants"),
                "{refused}"
            );
        }
        for text in [
            "define entity person; fun f($a: integer) -> integer: match $a == 1; return first $a;",
            "define attribute age value integer @range(1..2);",
            "undefine person;",
        ] {
            assert_eq!(checked(text), Ok(()), "{text}");
        }
    }

    #[test]
    fn a_comparison_with_a_variable_or_an_expression_on_a_side_is_kept() {
        for text in [
            "match let $x = 1; $x == 0;",
            "match let $x = 1; 1 == $x;",
            "given $a: integer, $b: integer;\nmatch $a == $b;",
            "match $bound_0 == 1;",
            "match (1) == 1;",
            "match 1 == 1 + 1;",
            "match abs(1) == 1;",
            "match $p isa person, has age == 36;",
            "match $p isa person, has age > 1 + 1; not { $p has name $n; $n == \"Ada\"; };",
            "match $p isa person; insert $p has name \"Ada\";",
        ] {
            assert_eq!(checked(text), Ok(()), "{text}");
        }
    }
}
