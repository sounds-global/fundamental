use fundamental_macros::Error;
use std::io;

/// Why a push could not be sent at all; what a push service answers is a
/// [`PushOutcome`](crate::PushOutcome).
#[derive(Debug, Error)]
#[non_exhaustive]
pub enum PushError {
    /// The payload would pass the 4096 bytes of Web Push once encrypted.
    #[error(
        code = "PUSH_012",
        message = "This message is too long to push",
        developer_message = "the payload is {actual} bytes long, over the {max} that Web Push carries",
        status = 413
    )]
    PayloadTooLarge {
        /// The most bytes a payload may have.
        max: usize,
        /// The bytes it has.
        actual: usize,
    },

    /// A topic is not 1 to 32 characters of the base64url alphabet.
    #[error(
        code = "PUSH_013",
        message = "The message could not be pushed",
        developer_message = "a push topic is 1 to 32 letters, digits, '-' or '_', which {topic:?} is not",
        status = 500
    )]
    InvalidTopic {
        /// The topic.
        topic: String,
    },

    /// A name added to the push service hosts is not a host name.
    #[error(
        code = "PUSH_014",
        message = "The push settings are not valid",
        developer_message = "{host:?} is not a host name a push service can have",
        status = 500
    )]
    InvalidHost {
        /// The name.
        host: String,
    },

    /// The subscription's public key is not a point on the P-256 curve, so nothing can be
    /// encrypted for it.
    #[error(
        code = "PUSH_015",
        message = "This push subscription is not valid",
        developer_message = "the subscription's keys.p256dh is not a point on the P-256 curve",
        status = 400
    )]
    InvalidKey {
        /// What the curve's crate says of it.
        #[source]
        cause: p256::elliptic_curve::Error,
    },

    /// The random source gave no bytes for a message's key pair or salt.
    #[error(
        code = "PUSH_016",
        message = "The message could not be pushed",
        developer_message = "the random source gave no bytes to encrypt with",
        status = 500,
        retryable
    )]
    RandomSource {
        /// Why it gave none.
        #[source]
        cause: io::Error,
    },
}
