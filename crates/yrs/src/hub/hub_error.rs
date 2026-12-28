//! Why a hub did not do what it was asked.

use crate::wire::EncodedBytesError;
use crate::{DocumentError, StoreError};
use fundamental_core::AnyError;
use fundamental_macros::Error;

/// Why a hub did not do what it was asked. A client is told only that its message was refused
/// and the reason goes to the log; the app's own code is answered with it. It never holds an
/// update or any content.
#[derive(Debug, Error)]
#[non_exhaustive]
pub enum HubError {
    /// The connection has not signed in.
    #[error(
        code = "YRS_010",
        message = "Sign in to open this document",
        developer_message = "the connection has no principal",
        status = 401
    )]
    NoPrincipal,

    /// The connection has not opened the document on this hub.
    #[error(
        code = "YRS_011",
        message = "This document is not open",
        developer_message = "the connection has not opened the document",
        status = 409
    )]
    NotOpen,

    /// The gate does not let the person open the document, or make this change.
    #[error(
        code = "YRS_012",
        message = "You may not do this",
        developer_message = "the gate said no",
        status = 403
    )]
    Denied,

    /// The gate could not answer, which counts as a no.
    #[error(
        code = "YRS_013",
        message = "You may not do this",
        developer_message = "the gate failed",
        status = 403
    )]
    Gate {
        /// What the gate said.
        #[source]
        cause: AnyError,
    },

    /// The bytes in the message are too long or not base64.
    #[error(transparent)]
    Bytes(#[from] EncodedBytesError),

    /// The document refused the client's update or state vector.
    #[error(transparent)]
    Document(#[from] DocumentError),

    /// The hub's own document does not open from what the store holds, or does not copy.
    #[error(
        code = "YRS_014",
        message = "The document could not be opened",
        developer_message = "the hub's own document does not open",
        status = 500
    )]
    Unreadable {
        /// What the document said of its own bytes.
        #[source]
        cause: DocumentError,
    },

    /// The store did not load the document or keep the update.
    #[error(transparent)]
    Store(#[from] StoreError),

    /// The connection has as many documents open as one connection may.
    #[error(
        code = "YRS_016",
        message = "Too many documents are open. Close one and try again",
        developer_message = "the connection already has {limit} documents open",
        status = 429
    )]
    TooManyOpen {
        /// The most documents one connection may have open.
        limit: usize,
    },

    /// The update would make the document larger than a document may be.
    #[error(
        code = "YRS_017",
        message = "This change makes the document too large",
        developer_message = "the document would hold {bytes} bytes, more than the {limit} allowed",
        status = 413
    )]
    DocumentTooLarge {
        /// How long the document's snapshot would be with the update applied.
        bytes: usize,
        /// The most bytes a document may hold.
        limit: usize,
    },

    /// The client's presence is not one awareness state of its own.
    #[error(
        code = "YRS_018",
        message = "This cursor could not be read",
        developer_message = "{bytes} bytes are not the sender's presence: {detail}",
        status = 400
    )]
    NotPresence {
        /// How many bytes were sent.
        bytes: usize,
        /// What was wrong with them, never a byte of them.
        detail: &'static str,
    },

    /// The app could not say who the principal is shown as.
    #[error(
        code = "YRS_019",
        message = "Your cursor could not be shown",
        developer_message = "the identities failed",
        status = 500
    )]
    Identity {
        /// What the app's identities said.
        #[source]
        cause: AnyError,
    },

    /// The app's projection did not take the document, so the update is not kept.
    #[error(
        code = "YRS_021",
        message = "This change could not be saved",
        developer_message = "the projection failed",
        status = 500
    )]
    Projection {
        /// What the app's projection said.
        #[source]
        cause: AnyError,
    },
}

impl HubError {
    /// Whether the connection does not have the document open, as far as it is told.
    pub(crate) fn closes(&self) -> bool {
        matches!(self, Self::NoPrincipal | Self::NotOpen)
    }

    /// Whether the hub's own side failed, not what the client sent.
    pub(crate) fn is_fault(&self) -> bool {
        matches!(
            self,
            Self::Gate { .. }
                | Self::Store(_)
                | Self::Unreadable { .. }
                | Self::Identity { .. }
                | Self::Projection { .. }
        )
    }
}

#[cfg(test)]
mod tests {
    use super::HubError;
    use crate::{DocumentError, StoreError};
    use fundamental_core::{AnyError, Error as _};

    #[test]
    fn every_variant_of_its_own_carries_its_own_code() {
        let cases = [
            (HubError::NoPrincipal, "YRS_010", 401),
            (HubError::NotOpen, "YRS_011", 409),
            (HubError::Denied, "YRS_012", 403),
            (
                HubError::Gate {
                    cause: AnyError::new(HubError::Denied),
                },
                "YRS_013",
                403,
            ),
            (
                HubError::Unreadable {
                    cause: DocumentError::NotAnUpdate {
                        bytes: 1,
                        detail: "x",
                    },
                },
                "YRS_014",
                500,
            ),
            (HubError::TooManyOpen { limit: 2 }, "YRS_016", 429),
            (
                HubError::DocumentTooLarge { bytes: 3, limit: 2 },
                "YRS_017",
                413,
            ),
            (
                HubError::NotPresence {
                    bytes: 1,
                    detail: "x",
                },
                "YRS_018",
                400,
            ),
            (
                HubError::Identity {
                    cause: AnyError::new(HubError::Denied),
                },
                "YRS_019",
                500,
            ),
            (
                HubError::Projection {
                    cause: AnyError::new(HubError::Denied),
                },
                "YRS_021",
                500,
            ),
        ];
        for (error, code, status) in cases {
            assert_eq!(error.error_code(), code);
            assert_eq!(error.http_status_code(), status, "{code}");
        }
    }

    #[test]
    fn a_forwarded_error_keeps_its_code() {
        let document = HubError::from(DocumentError::NotAnUpdate {
            bytes: 1,
            detail: "x",
        });
        let store = HubError::from(StoreError::SnapshotAhead { up_to: 2, last: 1 });

        assert_eq!(document.error_code(), "YRS_001");
        assert_eq!(store.error_code(), "YRS_005");
    }

    #[test]
    fn only_a_missing_principal_and_an_unopened_document_close() {
        let closes = [
            HubError::NoPrincipal,
            HubError::NotOpen,
            HubError::Denied,
            HubError::from(StoreError::SnapshotAhead { up_to: 2, last: 1 }),
        ]
        .map(|error| error.closes());

        assert_eq!(closes, [true, true, false, false]);
    }

    #[test]
    fn a_document_of_the_hub_that_does_not_open_is_the_hubs_fault_and_a_clients_bytes_are_not() {
        let not_an_update = || DocumentError::NotAnUpdate {
            bytes: 1,
            detail: "x",
        };
        let faults = [
            HubError::Unreadable {
                cause: not_an_update(),
            },
            HubError::from(not_an_update()),
        ]
        .map(|error| error.is_fault());

        assert_eq!(faults, [true, false]);
    }

    #[test]
    fn a_failing_gate_or_store_is_the_hubs_fault_and_a_refusal_is_not() {
        let faults = [
            HubError::Gate {
                cause: AnyError::new(HubError::Denied),
            },
            HubError::from(StoreError::SnapshotAhead { up_to: 2, last: 1 }),
            HubError::Denied,
            HubError::NotOpen,
            HubError::Identity {
                cause: AnyError::new(HubError::Denied),
            },
            HubError::Projection {
                cause: AnyError::new(HubError::Denied),
            },
        ]
        .map(|error| error.is_fault());

        assert_eq!(faults, [true, true, false, false, true, true]);
    }
}
