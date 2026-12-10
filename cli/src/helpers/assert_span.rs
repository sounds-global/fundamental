//! [`assert_span`]: the check a unit test makes that a span was opened with the fields it names.

/// Assert that `logs` holds a span named `name` carrying each `(field, value)` pair of `fields`,
/// in any order.
///
/// # Panics
/// When no span named `name` carries every pair; the message names the span, the missing field
/// and the captured logs.
#[track_caller]
pub(crate) fn assert_span(logs: &str, name: &str, fields: &[(&str, &str)]) {
    let spans = spans_named(logs, name);
    assert!(!spans.is_empty(), "no span `{name}` in the logs:\n{logs}");
    // One entry per span named `name`: the first pair of `fields` that span lacks, or `None`
    // when it carries them all. The assertion passes when any one span carries every pair, so
    // it fails only when every entry is `Some`; the first span's gap is the one reported.
    let mut first_missing_per_span = spans.iter().map(|span| {
        fields
            .iter()
            .find(|(field, value)| !has_field(span, field, value))
    });
    if let Some((field, value)) = first_missing_per_span.next().flatten()
        && first_missing_per_span.all(|other| other.is_some())
    {
        panic!("span `{name}` has no field `{field}={value}` in the logs:\n{logs}");
    }
}

/// The lines of `logs` logged at `level` (`"DEBUG"`, `"ERROR"`, ...), joined by newlines, for a
/// test that checks a span was opened at that level.
pub(crate) fn lines_at_level(logs: &str, level: &str) -> String {
    logs.lines()
        .filter(|line| line.contains(level))
        .collect::<Vec<_>>()
        .join("\n")
}

/// The field lists, between their braces, of every span named `name` in `logs`.
///
/// A span is `name{...}` with `name` not the tail of a longer name, at the start of a span
/// prefix or after the `:` that joins it to the span it is nested in.
fn spans_named<'a>(logs: &'a str, name: &str) -> Vec<&'a str> {
    let opening = format!("{name}{{");
    logs.match_indices(&opening)
        .filter(|&(at, _)| {
            !logs[..at]
                .chars()
                .next_back()
                .is_some_and(|before| before.is_alphanumeric() || before == '_')
        })
        .filter_map(|(at, _)| braced(&logs[at + opening.len()..]))
        .collect()
}

/// The text of `rest` up to the brace that closes the one just before it, skipping braces that
/// are nested or inside a quoted value; `None` when the line ends first.
fn braced(rest: &str) -> Option<&str> {
    let mut depth = 0_usize;
    let mut quoted = false;
    let mut escaped = false;
    for (at, character) in rest.char_indices() {
        match character {
            _ if escaped => escaped = false,
            '\\' if quoted => escaped = true,
            '"' => quoted = !quoted,
            '{' if !quoted => depth += 1,
            '}' if !quoted && depth == 0 => return Some(&rest[..at]),
            '}' if !quoted => depth -= 1,
            '\n' => return None,
            _ => {}
        }
    }
    None
}

/// Whether `span`, a span's field list, holds `field=value` as one whole field.
fn has_field(span: &str, field: &str, value: &str) -> bool {
    let pair = format!("{field}={value}");
    span.match_indices(&pair).any(|(at, _)| {
        let end = at + pair.len();
        (at == 0 || span[..at].ends_with(' '))
            && (end == span.len() || span[end..].starts_with(' '))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const LOGS: &str =
        "DEBUG outer{root=/work}:pick{index=2 domains=\"shop\"}: fun::helpers: picked\n";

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
