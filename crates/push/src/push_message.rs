use crate::{PushError, PushTopic, PushUrgency};
use std::fmt::{self, Debug, Formatter};
use std::time::Duration;
use tracing::instrument;

/// The bytes to deliver to a browser, and how its push service handles them.
///
/// `Debug` shows the payload's length and never its bytes.
#[derive(Clone, PartialEq, Eq)]
pub struct PushMessage {
    payload: Vec<u8>,
    ttl: Duration,
    urgency: PushUrgency,
    topic: Option<PushTopic>,
}

impl PushMessage {
    /// The most bytes a payload may have: the 4096 a push service takes, less the header (86), the
    /// padding's end (1) and the tag (16) that encryption adds (RFC 8291, section 4).
    pub const MAX_PAYLOAD_LEN: usize = 4096 - 86 - 1 - 16;

    /// A message of normal urgency and no topic. The push service holds it for at most `ttl` when
    /// the browser is not reachable; with zero it is delivered at once or dropped.
    ///
    /// # Errors
    ///
    /// [`PushError::PayloadTooLarge`] when `payload` is longer than [`Self::MAX_PAYLOAD_LEN`].
    #[instrument(name = "fundamental.push.message", skip(payload), fields(payload_len = payload.len()))]
    pub fn new(payload: Vec<u8>, ttl: Duration) -> Result<Self, PushError> {
        if payload.len() > Self::MAX_PAYLOAD_LEN {
            return Err(PushError::PayloadTooLarge {
                max: Self::MAX_PAYLOAD_LEN,
                actual: payload.len(),
            });
        }
        Ok(Self {
            payload,
            ttl,
            urgency: PushUrgency::default(),
            topic: None,
        })
    }

    /// The message with this urgency.
    #[must_use]
    pub fn with_urgency(mut self, urgency: PushUrgency) -> Self {
        self.urgency = urgency;
        self
    }

    /// The message under this topic, replacing one of the same topic the push service still holds.
    #[must_use]
    pub fn with_topic(mut self, topic: PushTopic) -> Self {
        self.topic = Some(topic);
        self
    }

    /// The bytes to deliver.
    #[must_use]
    pub fn payload(&self) -> &[u8] {
        &self.payload
    }

    /// How long the push service may hold the message.
    #[must_use]
    pub fn ttl(&self) -> Duration {
        self.ttl
    }

    /// How soon the message matters.
    #[must_use]
    pub fn urgency(&self) -> PushUrgency {
        self.urgency
    }

    /// The topic, if it has one.
    #[must_use]
    pub fn topic(&self) -> Option<&PushTopic> {
        self.topic.as_ref()
    }
}

impl Debug for PushMessage {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        f.debug_struct("PushMessage")
            .field("payload_len", &self.payload.len())
            .field("ttl", &self.ttl)
            .field("urgency", &self.urgency)
            .field("topic", &self.topic)
            .finish()
    }
}

#[cfg(test)]
mod tests {
    use super::PushMessage;
    use crate::{PushError, PushTopic, PushUrgency};
    use fundamental_core::Error as _;
    use std::time::Duration;

    const HOUR: Duration = Duration::from_secs(3600);

    #[test]
    fn a_payload_that_fits_once_encrypted_is_accepted() {
        for len in [0, 1, 3993] {
            let message = PushMessage::new(vec![7; len], HOUR).expect("a payload that fits");
            assert_eq!(message.payload().len(), len);
        }
    }

    #[test]
    fn a_payload_that_would_pass_4096_bytes_once_encrypted_is_refused() {
        let error = PushMessage::new(vec![7; 3994], HOUR).expect_err("one byte too many");
        assert!(matches!(
            error,
            PushError::PayloadTooLarge {
                max: 3993,
                actual: 3994
            }
        ));
        assert_eq!(error.error_code(), "PUSH_012");
        assert_eq!(error.http_status_code(), 413);
    }

    #[test]
    fn a_message_keeps_its_options() {
        let plain = PushMessage::new(b"hello".to_vec(), HOUR).expect("a message");
        assert_eq!(plain.ttl(), HOUR);
        assert_eq!(plain.urgency(), PushUrgency::Normal);
        assert_eq!(plain.topic(), None);

        let topic = PushTopic::new("order-42").expect("a topic");
        let message = plain
            .with_urgency(PushUrgency::High)
            .with_topic(topic.clone());
        assert_eq!(message.urgency(), PushUrgency::High);
        assert_eq!(message.topic(), Some(&topic));
    }

    #[test]
    fn debug_shows_the_payloads_length_and_not_its_bytes() {
        let message = PushMessage::new(b"hello".to_vec(), HOUR).expect("a message");
        assert_eq!(
            format!("{message:?}"),
            "PushMessage { payload_len: 5, ttl: 3600s, urgency: Normal, topic: None }"
        );
    }
}
