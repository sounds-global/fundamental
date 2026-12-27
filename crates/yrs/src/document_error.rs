//! Why a shared document refused what it was handed.

use fundamental_macros::Error;

/// A shared document refused bytes; never holds the bytes or any content of the document.
#[derive(Debug, Error)]
#[non_exhaustive]
pub enum DocumentError {
    /// The bytes do not decode as an update. The document is unchanged.
    #[error(
        code = "YRS_001",
        message = "This change could not be read",
        developer_message = "{bytes} bytes are not an update: {detail}",
        status = 400
    )]
    NotAnUpdate {
        /// How many bytes were handed in.
        bytes: usize,
        /// What was wrong with them, never the bytes.
        detail: &'static str,
    },

    /// The bytes decode as an update that cannot join the document. The document may hold a
    /// part of it: drop the document and open it again from a snapshot.
    #[error(
        code = "YRS_002",
        message = "This change does not fit the document",
        developer_message = "an update of {bytes} bytes was refused: {detail}",
        status = 400
    )]
    UpdateRejected {
        /// How many bytes were handed in.
        bytes: usize,
        /// Why the update does not fit, never its content.
        detail: &'static str,
    },

    /// The bytes do not decode as a state vector.
    #[error(
        code = "YRS_003",
        message = "This document state could not be read",
        developer_message = "{bytes} bytes are not a state vector: {detail}",
        status = 400
    )]
    NotAStateVector {
        /// How many bytes were handed in.
        bytes: usize,
        /// What was wrong with them, never the bytes.
        detail: &'static str,
    },
}

#[cfg(test)]
mod tests {
    use super::DocumentError;
    use fundamental_core::Error as _;

    #[test]
    fn every_variant_carries_its_own_code() {
        let (bytes, detail) = (3, "x");
        let cases = [
            (DocumentError::NotAnUpdate { bytes, detail }, "YRS_001"),
            (DocumentError::UpdateRejected { bytes, detail }, "YRS_002"),
            (DocumentError::NotAStateVector { bytes, detail }, "YRS_003"),
        ];
        for (error, code) in cases {
            assert_eq!(error.error_code(), code);
            assert_eq!(error.http_status_code(), 400, "{code}");
            assert!(!error.is_retryable(), "{code}");
        }
    }
}
