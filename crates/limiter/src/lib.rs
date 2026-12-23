//! An action limiter: how many times a subject may do something in how long a window.
//!
//! An app writes each limit as a [`LimitRule`] and asks its [`Limiter`] inside its own action,
//! with the subject each rule counts and the moment of the call. The answer is
//! [`LimitAnswer::Allowed`], or [`LimitAnswer::Refused`] with the seconds to wait.
//!
//! Windows are fixed: the window of a moment is that moment rounded down to the length of the
//! window, so two bursts either side of a window's end can come to twice the highest count.
//!
//! The counters live behind [`LimitStore`], which gets each subject only as a digest keyed by the
//! app's [`Keyring`](fundamental_encryption::Keyring) for [`LimitSubjectKey`]: a copy of the
//! counters names nobody. [`MemoryLimitStore`] keeps them in the process.
//!
//! `fundamental_cql` has a fixed-window limiter too, `RateLimit`. Use that one to shed requests by
//! one limit in a service that already keeps a YCQL counter table, when the key may be stored as it
//! is. Use this one when the subject is personal, when several rules answer together, or when the
//! counters live anywhere else.
//!
//! ```
//! use std::time::Duration;
//!
//! use fundamental_core::secrets::InMemorySecretString;
//! use fundamental_encryption::{Keyring, KeyringKeySettings, KeyringSettings};
//! use fundamental_limiter::{LimitAnswer, LimitRule, Limiter, MemoryLimitStore};
//!
//! # tokio::runtime::Builder::new_current_thread().build()?.block_on(async {
//! // An app reads these from its settings; the material is `<purpose>:<version>:<64 hex>`.
//! let keys = Keyring::from_settings(&KeyringSettings {
//!     current: 1,
//!     versions: vec![KeyringKeySettings {
//!         version: 1,
//!         material: InMemorySecretString::new(format!(
//!             "fundamental.limiter-subject.v1:1:{}",
//!             "5a".repeat(32)
//!         )),
//!     }],
//! })?;
//! let limiter = Limiter::new(MemoryLimitStore::default(), keys);
//!
//! let by_address = LimitRule::new("codes-by-address", 1, Duration::from_secs(3600))?;
//! let by_network = LimitRule::new("codes-by-network", 20, Duration::from_secs(60))?;
//! let asks = [(&by_address, "ada@example.com"), (&by_network, "192.0.2.7")];
//!
//! let now = "2026-12-23T10:15:00Z".parse()?;
//! assert_eq!(limiter.ask(&asks, now).await?, LimitAnswer::Allowed);
//! assert_eq!(
//!     limiter.ask(&asks, now).await?,
//!     LimitAnswer::Refused { retry_after_secs: 2700 }
//! );
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! # })?;
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```

#![forbid(unsafe_code)]
#![warn(missing_docs)]

mod limit_answer;
mod limit_counter;
mod limit_rule;
mod limit_store;
mod limit_subject_key;
mod limiter;
mod limiter_error;
mod memory_limit_store;

pub use limit_answer::LimitAnswer;
pub use limit_counter::LimitCounter;
pub use limit_rule::LimitRule;
pub use limit_store::LimitStore;
pub use limit_subject_key::LimitSubjectKey;
pub use limiter::Limiter;
pub use limiter_error::LimiterError;
pub use memory_limit_store::MemoryLimitStore;
