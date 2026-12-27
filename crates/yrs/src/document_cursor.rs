//! [`DocumentCursor`]: a place in a text that moves with the text.

use crate::shared_document::decoded;
use crate::{DocumentError, update_shape};
use tracing::instrument;
use yrs::StickyIndex;
use yrs::updates::encoder::Encode;

/// A cursor, or one end of a selection: a place in a text of a
/// [`SharedDocument`](crate::SharedDocument) that stays at its character when others type or
/// delete before it. [`SharedDocument::cursor`](crate::SharedDocument::cursor) makes one from
/// an index and [`SharedDocument::index_of`](crate::SharedDocument::index_of) says where it is
/// now; between people it travels as bytes, in Yjs's encoding of a relative position.
///
/// # Example
/// ```rust
/// use fundamental_core::Identifier;
/// use fundamental_yrs::{DocumentCursor, DocumentId, SharedDocument};
/// use uuid::Uuid;
/// use yrs::{Doc, ReadTxn, StateVector, Text, Transact};
///
/// let editor = Doc::new();
/// let body = editor.get_or_insert_text("body");
/// body.insert(&mut editor.transact_mut(), 0, "world");
/// let all = |editor: &Doc| editor.transact().encode_state_as_update_v1(&StateVector::default());
/// let mut document = SharedDocument::new(DocumentId::from_inner(Uuid::nil()));
/// document.apply_update(&all(&editor))?;
///
/// // A cursor before the `r`, sent to someone else as bytes.
/// let cursor = document.cursor("body", 2).expect("a place in the text");
/// let received = DocumentCursor::from_bytes(&cursor.to_bytes())?;
///
/// body.insert(&mut editor.transact_mut(), 0, "hello ");
/// document.apply_update(&all(&editor))?;
/// assert_eq!(document.index_of(&received), Some(8));
/// # Ok::<(), fundamental_yrs::DocumentError>(())
/// ```
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DocumentCursor {
    pub(crate) place: StickyIndex,
}

impl DocumentCursor {
    /// The cursor as bytes, for a presence state or any other message.
    #[must_use]
    pub fn to_bytes(&self) -> Vec<u8> {
        self.place.encode_v1()
    }

    /// Reads a cursor another copy of the document made.
    ///
    /// # Errors
    /// [`DocumentError::NotACursor`] if `bytes` do not decode.
    #[instrument(level = "debug", skip_all, fields(bytes = bytes.len()))]
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, DocumentError> {
        update_shape::cursor(bytes)
            .and_then(|()| decoded(bytes))
            .map(|place| Self { place })
            .map_err(|detail| DocumentError::NotACursor {
                bytes: bytes.len(),
                detail,
            })
    }
}

#[cfg(test)]
mod tests {
    use super::DocumentCursor;
    use crate::DocumentError;
    use fundamental_core::Error as _;

    fn refusal(bytes: &[u8]) -> &'static str {
        match DocumentCursor::from_bytes(bytes) {
            Err(DocumentError::NotACursor { detail, .. }) => detail,
            other => panic!("not refused as not a cursor: {other:?}"),
        }
    }

    #[test]
    fn a_cursor_read_from_its_bytes_is_the_same_cursor() {
        // Relative to block 3 of writer 5, in a text named `t`, and in a nested text.
        for bytes in [&[0, 5, 3, 0][..], &[1, 1, b't', 0x41], &[2, 5, 3, 0]] {
            let cursor = DocumentCursor::from_bytes(bytes).expect("a cursor");

            assert_eq!(cursor.to_bytes(), bytes);
        }
    }

    #[test]
    fn bytes_that_are_not_a_cursor_carry_their_own_code() {
        let refused = DocumentCursor::from_bytes(&[]).expect_err("no bytes");

        assert!(
            matches!(refused, DocumentError::NotACursor { bytes: 0, .. }),
            "{refused:?}"
        );
        assert_eq!(refused.error_code(), "YRS_020");
        assert_eq!(refused.http_status_code(), 400);
    }

    #[test]
    fn a_cursor_relative_to_nothing_the_encoding_has_is_refused() {
        assert_eq!(
            refusal(&[3, 5, 3, 0]),
            "a value is not one the encoding has"
        );
    }

    #[test]
    fn a_cursor_with_a_client_id_over_53_bits_is_refused_without_reaching_yrs() {
        let over_53_bits = [0, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x10, 0, 0];

        assert_eq!(refusal(&over_53_bits), "a client id is over 53 bits");
    }

    #[test]
    fn a_cursor_whose_name_is_longer_than_its_bytes_is_refused() {
        assert_eq!(
            refusal(&[1, 9, b't', 0]),
            "a count is larger than the bytes left"
        );
    }

    #[test]
    fn a_cursor_whose_side_runs_on_is_refused() {
        assert_eq!(
            refusal(&[0, 5, 3, 0x80, 0]),
            "a variable-length integer is malformed"
        );
    }

    #[test]
    fn a_cursor_cut_short_is_refused() {
        assert_eq!(refusal(&[0, 5, 3]), "the bytes end early");
    }
}
