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
//!
//! # A store on the app's own table
//!
//! Several servers share their counts through the app's database. The table is a model, so its
//! migration is generated like any other, and each call of the store is one statement:
//!
//! ```no_run
//! use fundamental_core::AnyError;
//! use fundamental_limiter::{LimitCounter, LimitStore};
//! use fundamental_macros::Model;
//! use fundamental_sql::{SqlError, SqlPool};
//!
//! #[derive(Clone, Model)]
//! #[model(
//!     sql,
//!     table = "limit_counts",
//!     index(name = "limit_counts_ended", columns = ["window_ends_at asc"])
//! )]
//! struct LimitCount {
//!     #[model(id)]
//!     rule: String,
//!     #[model(id)]
//!     subject: Vec<u8>,
//!     #[model(id)]
//!     window_ends_at: i64,
//!     count: i64,
//! }
//!
//! struct AppLimitStore {
//!     pool: SqlPool,
//! }
//!
//! impl LimitStore for AppLimitStore {
//!     async fn count(&self, counter: &LimitCounter) -> Result<u64, AnyError> {
//!         let mut conn = self.pool.connector().acquire().await.map_err(AnyError::new)?;
//!         let count: i64 = sqlx::query_scalar(
//!             "INSERT INTO limit_counts (rule, subject, window_ends_at, count) \
//!              VALUES ($1, $2, $3, 1) \
//!              ON CONFLICT (rule, subject, window_ends_at) \
//!              DO UPDATE SET count = limit_counts.count + 1 \
//!              RETURNING count",
//!         )
//!         .bind(counter.rule)
//!         .bind(counter.subject.as_bytes().as_slice())
//!         .bind(counter.window_ends_at)
//!         .fetch_one(&mut *conn)
//!         .await
//!         .map_err(|error| AnyError::new(SqlError::from(error)))?;
//!         Ok(count.unsigned_abs())
//!     }
//!
//!     async fn remove_ended(&self, moment: i64, at_most: u32) -> Result<u64, AnyError> {
//!         let mut conn = self.pool.connector().acquire().await.map_err(AnyError::new)?;
//!         let removed = sqlx::query(
//!             "DELETE FROM limit_counts WHERE (rule, subject, window_ends_at) IN \
//!              (SELECT rule, subject, window_ends_at FROM limit_counts \
//!               WHERE window_ends_at < $1 ORDER BY window_ends_at LIMIT $2)",
//!         )
//!         .bind(moment)
//!         .bind(i64::from(at_most))
//!         .execute(&mut *conn)
//!         .await
//!         .map_err(|error| AnyError::new(SqlError::from(error)))?;
//!         Ok(removed.rows_affected())
//!     }
//! }
//!
//! // In the app's tests, with `pool` on a test database whose table is empty:
//! # async fn proves(pool: SqlPool) {
//! fundamental_limiter::check_limit_store(&AppLimitStore { pool }).await;
//! # }
//! ```
//!
//! `check_limit_store` runs every contract test. It comes with the `test-support` feature
//! (`limiter-test-support` on `fundamental`): turn it on under `[dev-dependencies]` only.
//!
//! Counters of ended windows stay until the app removes them, so call
//! [`remove_ended`](LimitStore::remove_ended) from time to time, such as from a repeating job.
//! [`Limiter::store`] reaches it.

#![forbid(unsafe_code)]
#![warn(missing_docs)]

#[cfg(feature = "test-support")]
mod check_limit_store;
mod limit_answer;
mod limit_counter;
mod limit_rule;
mod limit_store;
mod limit_subject_key;
mod limiter;
mod limiter_error;
mod memory_limit_store;

#[cfg(feature = "test-support")]
pub use check_limit_store::check_limit_store;
pub use limit_answer::LimitAnswer;
pub use limit_counter::LimitCounter;
pub use limit_rule::LimitRule;
pub use limit_store::LimitStore;
pub use limit_subject_key::LimitSubjectKey;
pub use limiter::Limiter;
pub use limiter_error::LimiterError;
pub use memory_limit_store::MemoryLimitStore;
