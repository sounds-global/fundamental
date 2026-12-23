use std::future::Future;

use fundamental_core::AnyError;

use crate::LimitCounter;

/// Where the counters live: the port an app implements over its own table.
pub trait LimitStore: Send + Sync {
    /// Adds one to `counter` in one step and answers the new count, which starts at one.
    ///
    /// Two calls at once must answer two counts, so never read first and write after.
    ///
    /// # Errors
    ///
    /// The store's own error when the count was not kept; never a made-up count.
    fn count(
        &self,
        counter: &LimitCounter,
    ) -> impl Future<Output = Result<u64, AnyError>> + Send;
}
