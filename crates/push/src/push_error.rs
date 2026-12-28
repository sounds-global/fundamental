use fundamental_macros::Error;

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
}
