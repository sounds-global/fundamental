//! Web Push behind a port: a [`PushMessage`] goes to a browser's [`PushSubscription`] through a
//! [`PushSender`], which answers a [`PushOutcome`].
//!
//! The crate stores nothing: the app keeps its subscriptions and decides who gets what.
//!
//! [`WebPushSender`] is the sender that reaches the browsers' push services; the [`guide`] goes from
//! a new key pair to a first push.
//!
//! The feature `fake` adds `MemoryPushSender`, which records what was sent, and `conformance` adds
//! `Conformance`, the tests every sender passes.
//!
//! ```rust
//! use fundamental_push::{
//!     MemoryPushSender, PushMessage, PushOutcome, PushSender, PushServiceHosts, PushSubscription,
//! };
//! use std::time::Duration;
//!
//! # #[tokio::main(flavor = "current_thread")]
//! # async fn main() -> Result<(), Box<dyn std::error::Error>> {
//! // What the browser's `JSON.stringify(subscription)` gives.
//! let json = r#"{
//!     "endpoint": "https://fcm.googleapis.com/fcm/send/abc",
//!     "keys": {
//!         "p256dh": "BCVxsr7N_eNgVRqvHtD0zTZsEc6-VV-JvLexhqUzORcxaOzi6-AYWXvTBHm4bjyPjs7Vd8pZGH6SRpkNtoIAiw4",
//!         "auth": "BTBZMqHH6r4Tts7J_aSIgg"
//!     }
//! }"#;
//! let subscription = PushSubscription::from_json(json, &PushServiceHosts::default())?;
//! let message = PushMessage::new(b"Your order is on its way".to_vec(), Duration::from_secs(3600))?;
//!
//! let sender = MemoryPushSender::new();
//! match sender.send(&subscription, &message).await? {
//!     PushOutcome::Delivered => {}
//!     PushOutcome::Gone => { /* delete the subscription */ }
//!     PushOutcome::Refused => { /* sending it again will not help */ }
//!     PushOutcome::TryAgain { after } => { /* send it again, no sooner than `after` */ }
//! }
//! assert_eq!(sender.sent(), [(subscription, message)]);
//! # Ok(())
//! # }
//! ```

#![forbid(unsafe_code)]
#![deny(missing_docs)]

#[cfg(feature = "conformance")]
mod conformance;
mod encrypt;
mod generate_vapid_key;
pub mod guide;
mod http_transport;
#[cfg(feature = "fake")]
mod memory_push_sender;
mod public_addresses;
mod push_error;
mod push_message;
mod push_outcome;
mod push_sender;
mod push_service_hosts;
mod push_subscription;
mod push_topic;
mod push_urgency;
mod subscription_error;
mod transport;
mod vapid_signer;
mod web_push_sender;
mod web_push_settings;

#[cfg(feature = "conformance")]
pub use conformance::Conformance;
pub use generate_vapid_key::generate_vapid_key;
#[cfg(feature = "fake")]
pub use memory_push_sender::MemoryPushSender;
pub use push_error::PushError;
pub use push_message::PushMessage;
pub use push_outcome::PushOutcome;
pub use push_sender::PushSender;
pub use push_service_hosts::PushServiceHosts;
pub use push_subscription::PushSubscription;
pub use push_topic::PushTopic;
pub use push_urgency::PushUrgency;
pub use subscription_error::SubscriptionError;
pub use web_push_sender::WebPushSender;
pub use web_push_settings::WebPushSettings;
