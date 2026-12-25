//! [`is_envelope`]: whether a stored text is a ciphertext's envelope.

/// Whether `stored` is a sealed value: whether it starts as
/// [`ENVELOPE_PATTERN`](super::ENVELOPE_PATTERN) says an envelope does, decided without a
/// regular expression.
///
/// It is the test a store applies with the marker of an encrypted field, so a field in
/// transition, the run that converts its values and the store tell an envelope from plain
/// text the same way, on every backend. A value it takes for an envelope must open: a plain
/// text that starts exactly so is refused when read, never returned as it is.
///
/// ```
/// use fundamental_core::model::is_envelope;
///
/// assert!(is_envelope(r#"{"ciphertext":"QUJD","key_id":"pii","key_version":1}"#));
/// assert!(!is_envelope("influenza"));
/// assert!(!is_envelope(r#"{"key_id":"pii"}"#));
/// ```
#[must_use]
pub fn is_envelope(stored: &str) -> bool {
    let Some(rest) = stored.strip_prefix(r#"{"ciphertext":""#) else {
        return false;
    };
    let base64 = rest
        .bytes()
        .take_while(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'+' | b'/'))
        .count();
    if base64 == 0 {
        return false;
    }
    // The pattern takes at most two `=`, and then the quote that ends the ciphertext.
    let Some(padded) = rest.get(base64..) else {
        return false;
    };
    let after = padded.trim_start_matches('=');
    padded.len() - after.len() <= 2 && after.starts_with(r#"","key_id":""#)
}

#[cfg(test)]
mod tests {
    use regex::Regex;

    use super::is_envelope;
    use crate::model::ENVELOPE_PATTERN;

    #[test]
    fn what_a_plain_column_holds_is_not_taken_for_an_envelope() {
        let pattern = Regex::new(ENVELOPE_PATTERN).expect("a pattern");
        for plain in [
            "078-05-1120",
            "",
            r#"{"key_id":"default"}"#,
            r#"{"ciphertext":"","key_id":"pii"}"#,
            " {\"ciphertext\":\"QQ==\",\"key_id\":\"",
            "note\n{\"ciphertext\":\"QQ==\",\"key_id\":\"",
        ] {
            assert!(!pattern.is_match(plain), "{plain}");
            assert!(!is_envelope(plain), "{plain}");
        }
    }

    #[test]
    fn a_value_is_an_envelope_exactly_when_the_pattern_matches_it() {
        let pattern = Regex::new(ENVELOPE_PATTERN).expect("a pattern");
        for stored in [
            r#"{"ciphertext":"QQ==","key_id":"pii"}"#,
            r#"{"ciphertext":"QQ","key_id":""#,
            r#"{"ciphertext":"Q+/9=","key_id":"x"#,
            r#"{"ciphertext":"QQ===","key_id":"pii"}"#,
            r#"{"ciphertext":"Q=Q=","key_id":"pii"}"#,
            r#"{"ciphertext":"Q Q","key_id":"pii"}"#,
            r#"{"ciphertext":"QQ==", "key_id":"pii"}"#,
            r#"{"ciphertext":"QQ==","key_id":1}"#,
            r#"{"ciphertext":"é","key_id":"pii"}"#,
            r#"{"ciphertext":"QQ"#,
            r#"{"ciphertext":""#,
            "{",
        ] {
            assert_eq!(is_envelope(stored), pattern.is_match(stored), "{stored}");
        }
    }
}
