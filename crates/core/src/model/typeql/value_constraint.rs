//! [`ValueConstraint`]: a limit on the values an attribute may take.

use core::fmt;

use super::regex_literal::RegexLiteral;

/// A value constraint on an attribute type, or on one ownership of it.
///
/// TypeDB checks each when the value is written, not at commit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ValueConstraint {
    /// `@regex`: a string must match the pattern, in the syntax of Rust's `regex` crate. It
    /// is the pattern as the regex engine reads it (`r"^\d+$"`), and is one a
    /// [`RegexLiteral`] can hold.
    Regex(&'static str),
    /// `@values`: the value must be one of these, each already written as a TypeQL literal
    /// (`"draft"`, `3`).
    Values(&'static [&'static str]),
    /// `@range`: the value must lie between the bounds, each already written as a TypeQL
    /// literal; a missing bound is open.
    Range {
        /// The least allowed value.
        from: Option<&'static str>,
        /// The greatest allowed value.
        to: Option<&'static str>,
    },
}

impl fmt::Display for ValueConstraint {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Regex(pattern) => write!(f, "@regex({})", RegexLiteral(pattern)),
            Self::Values(values) => write_values(f, values),
            Self::Range { from, to } => {
                write!(f, "@range({}..{})", from.unwrap_or(""), to.unwrap_or(""))
            }
        }
    }
}

fn write_values(f: &mut fmt::Formatter<'_>, values: &[&str]) -> fmt::Result {
    f.write_str("@values(")?;
    for (index, value) in values.iter().enumerate() {
        if index > 0 {
            f.write_str(", ")?;
        }
        f.write_str(value)?;
    }
    f.write_str(")")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_regex_is_written_as_typedb_reads_it_with_each_backslash_once() {
        let regex = ValueConstraint::Regex(r"^\d+$");
        assert_eq!(regex.to_string(), r#"@regex("^\d+$")"#);
        let quoted = ValueConstraint::Regex(r#"^"\w+"$"#);
        assert_eq!(quoted.to_string(), r#"@regex("^\"\w+\"$")"#);
    }

    #[test]
    fn values_are_written_in_order() {
        let values = ValueConstraint::Values(&[r#""draft""#, r#""live""#]);
        assert_eq!(values.to_string(), r#"@values("draft", "live")"#);
    }

    #[test]
    fn a_range_leaves_a_missing_bound_open() {
        let closed = ValueConstraint::Range {
            from: Some("1"),
            to: Some("10"),
        };
        let open = ValueConstraint::Range {
            from: Some("0"),
            to: None,
        };
        assert_eq!(closed.to_string(), "@range(1..10)");
        assert_eq!(open.to_string(), "@range(0..)");
    }
}
