//! Why the document store could not do what was asked.

use fundamental_core::AnyError;
use fundamental_macros::Error;

/// A document store failed or refused; never holds an update, a snapshot or any content.
#[derive(Debug, Error)]
#[non_exhaustive]
pub enum StoreError {
    /// The store could not be reached or could not finish. Nothing was kept.
    #[error(
        code = "YRS_004",
        message = "The document is briefly unavailable. Try again shortly",
        developer_message = "the document store failed",
        status = 503,
        retryable
    )]
    Unavailable {
        /// What the store behind the port said.
        #[source]
        cause: AnyError,
    },

    /// A snapshot was put for a sequence number the log has not reached. Nothing was kept.
    #[error(
        code = "YRS_005",
        message = "The document could not be saved",
        developer_message = "a snapshot up to {up_to} is ahead of the log, which ends at {last}",
        status = 500
    )]
    SnapshotAhead {
        /// The sequence number the snapshot claimed to stand for.
        up_to: u64,
        /// The last sequence number the store gave out for the document.
        last: u64,
    },
}

#[cfg(test)]
mod tests {
    use super::StoreError;
    use fundamental_core::{AnyError, Error as _};

    #[test]
    fn every_variant_carries_its_own_code() {
        let ahead = || StoreError::SnapshotAhead { up_to: 2, last: 1 };
        let unavailable = StoreError::Unavailable {
            cause: AnyError::new(ahead()),
        };
        assert_eq!(unavailable.error_code(), "YRS_004");
        assert_eq!(unavailable.http_status_code(), 503);
        assert!(unavailable.is_retryable());
        assert_eq!(ahead().error_code(), "YRS_005");
        assert_eq!(ahead().http_status_code(), 500);
        assert!(!ahead().is_retryable());
    }
}
