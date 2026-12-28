use crate::{SearchError, TenantId, TenantKey};
use std::time::Duration;

/// Mints the keys a [`SearchIndex`](crate::SearchIndex) is searched with.
pub trait TenantKeys: Send + Sync + 'static {
    /// A key that finds the documents of `tenant` for `lifetime` from now.
    ///
    /// Check first that whoever gets it may see that tenant's documents.
    ///
    /// # Errors
    ///
    /// The refusal of the engine's signing key.
    fn mint(&self, tenant: &TenantId, lifetime: Duration) -> Result<TenantKey, SearchError>;
}
