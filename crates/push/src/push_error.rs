use fundamental_macros::Error;
use std::io;
use std::net::IpAddr;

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

    /// The configured private key is not one a push service can check a signature of. What it holds
    /// is not said, for it may be most of a real key.
    #[error(
        code = "PUSH_017",
        message = "The push settings are not valid",
        developer_message = "the VAPID private_key is not the base64url of a P-256 private key's 32 bytes",
        status = 500
    )]
    InvalidPrivateKey,

    /// The configured contact is not an address a push service can reach the app's people at.
    #[error(
        code = "PUSH_018",
        message = "The push settings are not valid",
        developer_message = "the VAPID contact is not a mailto: or https: address",
        status = 500
    )]
    InvalidContact,

    /// A push service's host resolves to an address of a private or local network, which is never
    /// called.
    #[error(
        code = "PUSH_019",
        message = "The message could not be pushed",
        developer_message = "the push service host {host} resolves to {address}, which is not a public address",
        status = 502
    )]
    PrivateAddress {
        /// The host.
        host: String,
        /// The first address of it that is not public.
        address: IpAddr,
    },

    /// The HTTP client could not be made, as when the system's certificates cannot be read.
    #[error(
        code = "PUSH_020",
        message = "The message could not be pushed",
        developer_message = "the HTTP client for the push services could not be made",
        status = 500
    )]
    HttpClient {
        /// Why not.
        #[source]
        cause: io::Error,
    },
}
