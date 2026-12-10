//! [`assert_span`]: the check a unit test makes that a span was opened with the fields it names.

/// Assert that `logs` holds a span named `name` carrying each `(field, value)` pair of `fields`,
/// in any order.
///
/// # Panics
/// When no span named `name` carries every pair; the message names the span, the missing field
/// and the captured logs.
#[track_caller]
pub(crate) fn assert_span(logs: &str, name: &str, fields: &[(&str, &str)]) {
    let _ = (logs, name, fields);
    unimplemented!()
}

#[cfg(test)]
mod tests {
    use super::*;

    const LOGS: &str = "DEBUG outer{root=/work}:pick{index=2 domains=\"shop\"}: fun::helpers: picked\n";

    #[test]
    fn fields_in_any_order_pass() {
        assert_span(LOGS, "pick", &[("domains", "\"shop\""), ("index", "2")]);
    }

    #[test]
    fn an_outer_span_of_the_prefix_is_found() {
        assert_span(LOGS, "outer", &[("root", "/work")]);
    }

    #[test]
    #[should_panic(expected = "span `pick` has no field `engine=\"sql\"`")]
    fn a_missing_field_fails() {
        assert_span(LOGS, "pick", &[("index", "2"), ("engine", "\"sql\"")]);
    }

    #[test]
    #[should_panic(expected = "span `pick` has no field `index=3`")]
    fn a_wrong_value_fails() {
        assert_span(LOGS, "pick", &[("index", "3")]);
    }

    #[test]
    #[should_panic(expected = "span `pick` has no field `root=/work`")]
    fn a_field_from_another_span_does_not_count() {
        assert_span(LOGS, "pick", &[("root", "/work")]);
    }

    #[test]
    #[should_panic(expected = "no span `ick`")]
    fn a_name_ending_another_spans_name_is_not_that_span() {
        assert_span(LOGS, "ick", &[]);
    }
}
