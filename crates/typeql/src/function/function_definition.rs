//! [`function_definition`]: the `fun` text of a function.

use fundamental_core::model::typeql::check_label;

use crate::QueryPart;

/// What stands where a label cannot be one: no TypeQL, so the definition is refused whole.
const REFUSED: &str = "<not a label>";

/// The definition of the function `name`: `fun name($a: type, …) -> …:` and its `body`.
///
/// `arguments` are each a variable's name and its type, `returns` the types answered, and
/// `stream` whether it answers every match (`-> { … }`) and not one. `#[typeql::function]`
/// calls it; the name, the argument names and the body's text were checked by TypeDB's grammar
/// when the attribute expanded. A type or a label that cannot be one is written as text no
/// grammar accepts, so a schema never takes it.
///
/// ```
/// use fundamental_typeql::{QueryPart, function_definition};
///
/// let text = function_definition(
///     "colleagues",
///     &[("person", "person")],
///     (&["person"], true),
///     &[
///         QueryPart::Text("match $e isa "),
///         QueryPart::Label("employment"),
///         QueryPart::Text(", links (employee: $person, employee: $c);\nreturn { $c };"),
///     ],
/// );
/// assert_eq!(
///     text,
///     "fun colleagues($person: person) -> { person }:\n\
///      match $e isa employment, links (employee: $person, employee: $c);\n\
///      return { $c };"
/// );
/// ```
#[must_use]
pub fn function_definition(
    name: &str,
    arguments: &[(&str, &str)],
    (returns, stream): (&[&str], bool),
    body: &[QueryPart<'_>],
) -> String {
    let arguments: Vec<String> = arguments
        .iter()
        .map(|(variable, declared)| format!("${variable}: {}", type_name(declared)))
        .collect();
    let returned: Vec<&str> = returns.iter().map(|declared| type_name(declared)).collect();
    let returned = if stream {
        format!("{{ {} }}", returned.join(", "))
    } else {
        returned.join(", ")
    };
    let mut text = format!("fun {name}({}) -> {returned}:\n", arguments.join(", "));
    for part in body {
        match part {
            QueryPart::Text(written) => text.push_str(written),
            QueryPart::Label(declared) => text.push_str(label(declared)),
        }
    }
    text
}

/// The value types a signature may name, as TypeQL writes them.
const VALUE_TYPES: [&str; 9] = [
    "boolean",
    "integer",
    "double",
    "decimal",
    "string",
    "date",
    "datetime",
    "datetime-tz",
    "duration",
];

/// `declared`, when it is a value type or can be a label.
fn type_name(declared: &str) -> &str {
    if VALUE_TYPES.contains(&declared) {
        declared
    } else {
        label(declared)
    }
}

/// `declared`, when it can be a label.
fn label(declared: &str) -> &str {
    match check_label(declared) {
        Ok(()) => declared,
        Err(_) => REFUSED,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_answer_is_returned_bare_and_several_types_are_listed() {
        let text = function_definition(
            "name_and_age",
            &[("id", "string")],
            (&["name", "integer"], false),
            &[QueryPart::Text(
                "match $p isa person, has pid == $id, has name $n, has age $a; let $v = $a + 0;\n\
                 return first $n, $v;",
            )],
        );
        assert_eq!(
            text,
            "fun name_and_age($id: string) -> name, integer:\n\
             match $p isa person, has pid == $id, has name $n, has age $a; let $v = $a + 0;\n\
             return first $n, $v;"
        );
        typeql::parse_definition_function(&text).expect("the grammar accepts it");
    }

    #[test]
    fn a_function_of_no_argument_has_empty_parentheses() {
        let text = function_definition(
            "head_count",
            &[],
            (&["integer"], false),
            &[QueryPart::Text("match $p isa person;\nreturn count;")],
        );
        assert_eq!(
            text,
            "fun head_count() -> integer:\nmatch $p isa person;\nreturn count;"
        );
        typeql::parse_definition_function(&text).expect("the grammar accepts it");
    }

    #[test]
    fn a_label_that_cannot_be_one_makes_text_the_grammar_refuses() {
        let text = function_definition(
            "people",
            &[],
            (&["person"], true),
            &[
                QueryPart::Text("match $p isa "),
                QueryPart::Label("person; delete $p"),
                QueryPart::Text(";\nreturn { $p };"),
            ],
        );
        assert!(!text.contains("delete"), "{text}");
        typeql::parse_definition_function(&text).expect_err("refused");
    }
}
