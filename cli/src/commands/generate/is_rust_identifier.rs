//! [`is_rust_identifier`]: whether a segment of a path a generator reads or writes is a Rust
//! identifier.

/// Whether `segment` is an ASCII Rust identifier: a letter or `_`, then letters, digits and `_`,
/// and not `_` alone, which Rust reserves and no path segment can be.
pub(super) fn is_rust_identifier(segment: &str) -> bool {
    let mut chars = segment.chars();
    segment != "_"
        && chars
            .next()
            .is_some_and(|first| first.is_ascii_alphabetic() || first == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_word_is_an_identifier() {
        assert!(is_rust_identifier("MineRow"));
    }

    #[test]
    fn a_leading_underscore_and_digits_after_the_first_are_allowed() {
        assert!(is_rust_identifier("_row2"));
    }

    #[test]
    fn an_empty_segment_is_no_identifier() {
        assert!(!is_rust_identifier(""));
    }

    #[test]
    fn an_underscore_alone_is_no_identifier() {
        assert!(!is_rust_identifier("_"));
    }

    #[test]
    fn a_leading_digit_is_no_identifier() {
        assert!(!is_rust_identifier("9lives"));
    }

    #[test]
    fn punctuation_is_no_identifier() {
        assert!(!is_rust_identifier("Mine-Row"));
    }
}
