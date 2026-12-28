use crate::PushError;
use tracing::instrument;

/// A name under which a newer message replaces one the push service still holds.
///
/// The push service reads it: put nothing private in it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PushTopic(String);

impl PushTopic {
    /// The topic `topic`: 1 to 32 letters, digits, `-` or `_`, as RFC 8030 has it.
    ///
    /// # Errors
    ///
    /// [`PushError::InvalidTopic`] when it is anything else.
    #[instrument(name = "fundamental.push.topic", skip_all)]
    pub fn new(topic: &str) -> Result<Self, PushError> {
        let allowed = |byte: u8| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_';
        if (1..=32).contains(&topic.len()) && topic.bytes().all(allowed) {
            Ok(Self(topic.to_owned()))
        } else {
            Err(PushError::InvalidTopic {
                topic: topic.to_owned(),
            })
        }
    }

    /// The topic as text.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[cfg(test)]
mod tests {
    use super::PushTopic;
    use crate::PushError;
    use fundamental_core::Error as _;

    #[test]
    fn a_topic_is_1_to_32_characters_of_base64url() {
        let longest = "a".repeat(32);
        for topic in ["a", "Order-42_status", longest.as_str()] {
            assert_eq!(PushTopic::new(topic).expect("a topic").as_str(), topic);
        }
    }

    #[test]
    fn any_other_topic_is_refused() {
        let too_long = "a".repeat(33);
        for topic in ["", "order 42", "a\r\nb", "é", "a=", too_long.as_str()] {
            let error = PushTopic::new(topic).expect_err("not a topic");
            assert!(
                matches!(&error, PushError::InvalidTopic { topic: named } if named == topic),
                "{error:?}"
            );
            assert_eq!(error.error_code(), "PUSH_013");
            assert_eq!(error.http_status_code(), 500);
        }
    }
}
