//! [`check_function`]: the check of one function definition.

use typeql::schema::definable::Function;

use crate::walk::no_two_literals_compared;

/// Refuses `function` when its body compares two literals.
///
/// # Errors
/// What is wrong with the comparison, why, and what to write instead.
pub fn check_function(function: &Function) -> Result<(), String> {
    no_two_literals_compared(&function.block.stages)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn checked(body: &str) -> Result<(), String> {
        let text = format!("fun f($a: integer) -> integer:\n{body}");
        check_function(&typeql::parse_definition_function(&text).expect("a function"))
    }

    #[test]
    fn a_body_that_compares_two_literals_is_refused() {
        let refused = checked("match not { 1 == 0; }; return first $a;").expect_err("refused");
        assert!(
            refused.starts_with("`1 == 0` compares two constants"),
            "{refused}"
        );
    }

    #[test]
    fn a_body_that_compares_its_arguments_is_kept() {
        assert_eq!(checked("match $a == 1; return first $a;"), Ok(()));
    }
}
