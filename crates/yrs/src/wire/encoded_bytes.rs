//! [`EncodedBytes`]: an update or a state vector as it travels in a JSON message.

use base64::DecodeError;
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use fundamental_macros::Error;
use serde::{Deserialize, Serialize};
use std::fmt::{Debug, Formatter, Result as FmtResult};
use tracing::instrument;

/// Bytes as padded standard base64, the form a JSON message carries them in; nothing is decoded
/// until [`decode`](Self::decode) is given a bound.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct EncodedBytes(String);

impl EncodedBytes {
    /// Encodes `bytes` for a message.
    #[must_use]
    pub fn encode(bytes: &[u8]) -> Self {
        Self(STANDARD.encode(bytes))
    }

    /// The bytes, when they are at most `limit` long; the length is checked on the text, before
    /// anything is decoded.
    ///
    /// # Errors
    /// [`EncodedBytesError::TooLarge`] when the bytes would be longer than `limit`, and
    /// [`EncodedBytesError::NotBase64`] when the text is not padded standard base64.
    #[instrument(level = "debug", skip_all, fields(encoded = self.0.len(), limit))]
    pub fn decode(&self, limit: usize) -> Result<Vec<u8>, EncodedBytesError> {
        let encoded = self.0.len();
        let too_large = EncodedBytesError::TooLarge { encoded, limit };
        if encoded > limit.div_ceil(3).saturating_mul(4) {
            return Err(too_large);
        }
        let bytes = STANDARD
            .decode(&self.0)
            .map_err(|cause| not_base64(encoded, &cause))?;
        // The last group may hold one or two bytes more than the bound on the text lets through.
        if bytes.len() > limit {
            return Err(too_large);
        }
        Ok(bytes)
    }
}

/// Shows the length of the text and never the bytes: they are a document's content.
impl Debug for EncodedBytes {
    fn fmt(&self, f: &mut Formatter<'_>) -> FmtResult {
        f.debug_struct("EncodedBytes")
            .field("encoded", &self.0.len())
            .finish()
    }
}

/// Why [`EncodedBytes::decode`] gave no bytes; never holds the text.
#[derive(Debug, Error)]
#[non_exhaustive]
pub enum EncodedBytesError {
    /// The bytes would be longer than the bound. Nothing was decoded.
    #[error(
        code = "YRS_006",
        message = "This change is too large",
        developer_message = "{encoded} characters of base64 hold more than the {limit} bytes allowed",
        status = 413
    )]
    TooLarge {
        /// How long the text is.
        encoded: usize,
        /// The most bytes it may decode to.
        limit: usize,
    },

    /// The text is not padded standard base64.
    #[error(
        code = "YRS_007",
        message = "This change could not be read",
        developer_message = "{encoded} characters are not padded standard base64: {detail} at {at}",
        status = 400
    )]
    NotBase64 {
        /// How long the text is.
        encoded: usize,
        /// What was wrong with it, never a character of it.
        detail: &'static str,
        /// Where: the offset of the character, or the length of the text when its length or
        /// its padding is wrong.
        at: usize,
    },
}

/// What the decoder said, without the character it stopped at.
fn not_base64(encoded: usize, cause: &DecodeError) -> EncodedBytesError {
    let (detail, at) = match *cause {
        DecodeError::InvalidByte(at, _) => ("a character outside the alphabet", at),
        DecodeError::InvalidLength(at) => ("a length no base64 text has", at),
        DecodeError::InvalidLastSymbol(at, _) => ("a last character with bits left over", at),
        DecodeError::InvalidPadding => ("wrong padding", encoded),
    };
    EncodedBytesError::NotBase64 {
        encoded,
        detail,
        at,
    }
}

#[cfg(test)]
mod tests {
    use super::{EncodedBytes, EncodedBytesError};
    use fundamental_core::Error as _;
    use serde_json::{from_str, json, to_value};

    #[test]
    fn bytes_travel_as_a_base64_string_and_come_back() {
        let encoded = EncodedBytes::encode(&[0, 255, 16]);

        assert_eq!(to_value(&encoded).expect("a string"), json!("AP8Q"));
        assert_eq!(encoded.decode(3).expect("within the bound"), [0, 255, 16]);
    }

    #[test]
    fn text_longer_than_the_bound_allows_is_refused_before_it_is_decoded() {
        // Not base64 at all: only the length check can answer `TooLarge` for it.
        let text: EncodedBytes = from_str(r#""!!!!!!!!""#).expect("a string");

        let error = text
            .decode(3)
            .expect_err("eight characters for three bytes");

        assert!(matches!(
            error,
            EncodedBytesError::TooLarge {
                encoded: 8,
                limit: 3
            }
        ));
        assert_eq!(error.error_code(), "YRS_006");
        assert_eq!(error.http_status_code(), 413);
    }

    #[test]
    fn bytes_one_over_a_bound_that_shares_their_last_group_are_refused() {
        let error = EncodedBytes::encode(&[1, 2, 3])
            .decode(2)
            .expect_err("three bytes for a bound of two");

        assert!(matches!(
            error,
            EncodedBytesError::TooLarge { limit: 2, .. }
        ));
    }

    #[test]
    fn text_that_is_not_base64_is_refused_with_what_was_wrong_and_where() {
        let text: EncodedBytes = from_str(r#""a b!""#).expect("a string");

        let error = text.decode(64).expect_err("a space and a bang");

        assert!(matches!(
            error,
            EncodedBytesError::NotBase64 {
                encoded: 4,
                detail: "a character outside the alphabet",
                at: 1
            }
        ));
        assert_eq!(error.error_code(), "YRS_007");
        assert_eq!(error.http_status_code(), 400);
    }

    #[test]
    fn text_with_its_padding_cut_off_is_refused_as_wrong_padding() {
        let text: EncodedBytes = from_str(r#""AA""#).expect("a string");

        let error = text.decode(64).expect_err("one byte without its padding");

        assert!(matches!(
            error,
            EncodedBytesError::NotBase64 {
                detail: "wrong padding",
                at: 2,
                ..
            }
        ));
    }

    #[test]
    fn debug_shows_a_length_and_none_of_the_bytes() {
        let shown = format!("{:?}", EncodedBytes::encode(b"secret words"));

        assert_eq!(shown, "EncodedBytes { encoded: 16 }");
    }
}
