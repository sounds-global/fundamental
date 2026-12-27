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

    /// The bytes decode as an update that cannot join the document: one of its blocks names as
    /// its parent a block that is not a shared type. The document may hold a part of the
    /// update: drop the document and open it again from a snapshot.
    #[error(
        code = "YRS_002",
        message = "This change does not fit the document",
        developer_message = "an update of {bytes} bytes was refused: its parent block {clock} of writer {writer} holds content of kind {kind}, not a shared type",
        status = 400
    )]
    UpdateRejected {
        /// How many bytes were handed in.
        bytes: usize,
        /// The writer of the block named as a parent.
        writer: u64,
        /// That block's clock.
        clock: u32,
        /// The Yjs content kind that block holds, a number and never the content.
        kind: u8,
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

    /// The bytes do not decode as a cursor.
    #[error(
        code = "YRS_020",
        message = "This cursor could not be read",
        developer_message = "{bytes} bytes are not a cursor: {detail}",
        status = 400
    )]
    NotACursor {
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
            (
                DocumentError::UpdateRejected {
                    bytes,
                    writer: 5,
                    clock: 0,
                    kind: 4,
                },
                "YRS_002",
            ),
            (DocumentError::NotAStateVector { bytes, detail }, "YRS_003"),
            (DocumentError::NotACursor { bytes, detail }, "YRS_020"),
        ];
        for (error, code) in cases {
            assert_eq!(error.error_code(), code);
            assert_eq!(error.http_status_code(), 400, "{code}");
            assert!(!error.is_retryable(), "{code}");
        }
    }
}
