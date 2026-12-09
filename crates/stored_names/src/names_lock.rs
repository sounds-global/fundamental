//! The `names.lock` file: its name and its line format.

use core::fmt;

use super::StoredNameKind;

/// The committed file, beside the app crate's `Cargo.toml`.
pub const FILE: &str = "names.lock";

/// The line of `names.lock` for `name` of `kind`, without its line end: `<kind> <name>`.
#[must_use]
pub fn line(kind: StoredNameKind, name: &str) -> String {
    format!("{kind} {name}")
}

/// A line of `names.lock` that is not `<kind> <name>`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RefusedLine {
    /// The line's number in the file, from 1.
    pub number: usize,
    /// The line, trimmed.
    pub text: String,
}

impl fmt::Display for RefusedLine {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "line {} is `{}`, and a line is `job <name>`, `slice <name>` or `projection <name>`",
            self.number, self.text
        )
    }
}

/// The `(kind, name)` each line of `text` records, in order; a blank line or one starting with
/// `#` says nothing.
///
/// # Errors
/// The first line that is not `<kind> <name>`.
pub fn recorded(text: &str) -> Result<Vec<(StoredNameKind, String)>, RefusedLine> {
    let mut recorded = Vec::new();
    for (index, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let mut words = line.split_whitespace();
        let kind = words.next().and_then(StoredNameKind::of_word);
        match (kind, words.next(), words.next()) {
            (Some(kind), Some(name), None) => recorded.push((kind, name.to_owned())),
            _ => {
                return Err(RefusedLine {
                    number: index.saturating_add(1),
                    text: line.to_owned(),
                });
            }
        }
    }
    Ok(recorded)
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEXT: &str = "# written by fun\n\njob lapse_hold\nslice mine\njob invoice.reminder\n";

    #[test]
    fn the_file_is_named_names_lock() {
        assert_eq!(FILE, "names.lock");
    }

    #[test]
    fn a_name_is_its_kind_and_itself_on_a_line() {
        assert_eq!(line(StoredNameKind::Job, "lapse_hold"), "job lapse_hold");
    }

    #[test]
    fn the_names_are_read_in_order_past_comments_and_blank_lines() {
        assert_eq!(
            recorded(TEXT),
            Ok(vec![
                (StoredNameKind::Job, "lapse_hold".to_owned()),
                (StoredNameKind::Slice, "mine".to_owned()),
                (StoredNameKind::Job, "invoice.reminder".to_owned()),
            ])
        );
    }

    #[test]
    fn a_line_is_read_past_its_surrounding_space_and_line_end() {
        assert_eq!(
            recorded("  job lapse_hold \r\n"),
            Ok(vec![(StoredNameKind::Job, "lapse_hold".to_owned())])
        );
    }

    #[test]
    fn a_line_whose_first_word_is_no_kind_is_refused_with_its_number() {
        let refused = recorded("job lapse_hold\ntable holds\n").expect_err("`table` is no kind");
        assert_eq!(refused.number, 2);
        assert_eq!(refused.text, "table holds");
        assert!(
            refused.to_string().contains("line 2 is `table holds`"),
            "{refused}"
        );
    }

    #[test]
    fn a_line_with_two_names_is_refused_with_its_number() {
        let refused = recorded("job a b\n").expect_err("two names on one line");
        assert_eq!(refused.number, 1);
    }

    #[test]
    fn a_line_with_a_kind_alone_is_refused() {
        assert!(recorded("job\n").is_err());
    }
}
