use crate::{SearchError, TenantId, TenantKey};
#[cfg(any(feature = "fake", feature = "meilisearch"))]
use chrono::{DateTime, TimeDelta, Utc};
use std::time::Duration;

/// Mints the keys a [`SearchIndex`](crate::SearchIndex) is searched with.
pub trait TenantKeys: Send + Sync + 'static {
    /// A key that finds the documents of `tenant` for `lifetime` from now, in the kinds declared
    /// so far; whether it finds a kind declared later is the engine's own.
    ///
    /// Check first that whoever gets it may see that tenant's documents.
    ///
    /// # Errors
    ///
    /// The refusal of the engine's signing key.
    fn mint(&self, tenant: &TenantId, lifetime: Duration) -> Result<TenantKey, SearchError>;
}

/// `by` after `moment`, or the last moment there is.
#[cfg(any(feature = "fake", feature = "meilisearch"))]
pub(crate) fn later(moment: DateTime<Utc>, by: Duration) -> DateTime<Utc> {
    TimeDelta::from_std(by)
        .ok()
        .and_then(|by| moment.checked_add_signed(by))
        .unwrap_or(DateTime::<Utc>::MAX_UTC)
}
