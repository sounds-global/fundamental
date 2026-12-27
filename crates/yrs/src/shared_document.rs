//! [`SharedDocument`]: one text several people edit at once.

use crate::{DocumentCursor, DocumentError, DocumentId, update_shape};
use std::fmt;
use std::panic::catch_unwind;
use tracing::{instrument, warn};
use yrs::encoding::read::Error as ReadError;
use yrs::error::UpdateError;
use yrs::updates::decoder::Decode;
use yrs::updates::encoder::Encode;
use yrs::{Assoc, Doc, IndexedSequence, ReadTxn, StateVector, Transact, Update};

/// A Yjs document with an id. It changes only by applying encoded updates, and its `Debug`
/// shows the id alone, never what is written in it.
///
/// # Example
/// ```rust
/// use fundamental_core::Identifier;
/// use fundamental_yrs::{DocumentId, SharedDocument};
/// use uuid::Uuid;
/// use yrs::{Doc, ReadTxn, StateVector, Text, Transact};
///
/// // A writer's editor is a Yjs document, and what it sends is an encoded update.
/// let editor = Doc::new();
/// editor
///     .get_or_insert_text("body")
///     .insert(&mut editor.transact_mut(), 0, "hello");
/// let update = editor
///     .transact()
///     .encode_state_as_update_v1(&StateVector::default());
///
/// let id = DocumentId::from_inner(Uuid::nil());
/// let mut kept = SharedDocument::new(id);
/// kept.apply_update(&update)?;
///
/// // A copy that is behind says what it holds and gets what it lacks.
/// let mut behind = SharedDocument::new(id);
/// behind.apply_update(&kept.update_since(&behind.state_vector())?)?;
/// assert_eq!(behind.state_vector(), kept.state_vector());
///
/// // A snapshot opens on its own.
/// let opened = SharedDocument::from_snapshot(id, &kept.snapshot())?;
/// assert_eq!(opened.state_vector(), kept.state_vector());
/// # Ok::<(), fundamental_yrs::DocumentError>(())
/// ```
pub struct SharedDocument {
    id: DocumentId,
    doc: Doc,
}

impl SharedDocument {
    /// An empty document.
    #[must_use]
    pub fn new(id: DocumentId) -> Self {
        Self {
            id,
            doc: Doc::new(),
        }
    }

    /// Opens a document from a [`snapshot`](Self::snapshot); nothing else is needed.
    ///
    /// # Errors
    /// As [`apply_update`](Self::apply_update), for bytes that are not a snapshot.
    #[instrument(level = "debug", skip_all, fields(document = %id, bytes = snapshot.len()))]
    pub fn from_snapshot(id: DocumentId, snapshot: &[u8]) -> Result<Self, DocumentError> {
        let mut document = Self::new(id);
        document.apply_update(snapshot)?;
        Ok(document)
    }

    /// Which document this is.
    #[must_use]
    pub fn id(&self) -> DocumentId {
        self.id
    }

    /// Applies an encoded update. One applied before changes nothing, and updates give the
    /// same document in any order.
    ///
    /// # Errors
    /// [`DocumentError::NotAnUpdate`] if `update` does not decode: the document is unchanged.
    /// [`DocumentError::UpdateRejected`] if it decodes and cannot join the document, which may
    /// then hold a part of it.
    #[instrument(level = "debug", skip_all, fields(document = %self.id, bytes = update.len()))]
    pub fn apply_update(&mut self, update: &[u8]) -> Result<(), DocumentError> {
        let bytes = update.len();
        let update: Update = update_shape::update(update)
            .and_then(|()| decoded(update))
            .map_err(|detail| DocumentError::NotAnUpdate { bytes, detail })?;
        self.doc.transact_mut().apply_update(update).map_err(
            |UpdateError::InvalidParent(parent, kind)| DocumentError::UpdateRejected {
                bytes,
                writer: parent.client.get(),
                clock: parent.clock,
                kind,
            },
        )
    }

    /// What the document holds of each writer, encoded: hand it to
    /// [`update_since`](Self::update_since) of another copy to get what this one lacks.
    #[must_use]
    #[instrument(level = "debug", skip_all, fields(document = %self.id))]
    pub fn state_vector(&self) -> Vec<u8> {
        self.doc.transact().state_vector().encode_v1()
    }

    /// The update that brings a copy at `state_vector` up to this document.
    ///
    /// # Errors
    /// [`DocumentError::NotAStateVector`] if `state_vector` does not decode.
    #[instrument(level = "debug", skip_all, fields(document = %self.id, bytes = state_vector.len()))]
    pub fn update_since(&self, state_vector: &[u8]) -> Result<Vec<u8>, DocumentError> {
        let theirs: StateVector = update_shape::state_vector(state_vector)
            .and_then(|()| decoded(state_vector))
            .map_err(|detail| DocumentError::NotAStateVector {
                bytes: state_vector.len(),
                detail,
            })?;
        Ok(self.doc.transact().encode_state_as_update_v1(&theirs))
    }

    /// The whole state of the document as one update that
    /// [`from_snapshot`](Self::from_snapshot) opens on its own.
    #[must_use]
    #[instrument(level = "debug", skip_all, fields(document = %self.id))]
    pub fn snapshot(&self) -> Vec<u8> {
        self.doc
            .transact()
            .encode_state_as_update_v1(&StateVector::default())
    }

    /// A cursor before the character at `index` of the text named `text`, or at its end when
    /// `index` is the text's length. The index counts the bytes of the text as UTF-8.
    /// `None` when the document has no such text or the text is shorter.
    #[must_use]
    #[instrument(level = "debug", skip_all, fields(document = %self.id, index))]
    pub fn cursor(&self, text: &str, index: u32) -> Option<DocumentCursor> {
        let txn = self.doc.transact();
        let place = txn
            .get_text(text)?
            .sticky_index(&txn, index, Assoc::After)?;
        Some(DocumentCursor { place })
    }

    /// Where `cursor` is now: the index of its character in its text, counted as
    /// [`cursor`](Self::cursor) counts. It follows the character through what others typed
    /// and deleted before it, and stands where the character was once that is deleted.
    /// `None` when the document does not hold what the cursor was made from.
    #[must_use]
    #[instrument(level = "debug", skip_all, fields(document = %self.id))]
    pub fn index_of(&self, cursor: &DocumentCursor) -> Option<u32> {
        let offset = cursor.place.get_offset(&self.doc.transact())?;
        Some(offset.index)
    }

    /// A copy that changes on its own: an update applied to it leaves this document as it
    /// was, so an update can be tried on the copy first.
    ///
    /// # Errors
    /// As [`from_snapshot`](Self::from_snapshot), should the document's own snapshot not open.
    #[instrument(level = "debug", skip_all, fields(document = %self.id))]
    pub fn copy(&self) -> Result<Self, DocumentError> {
        Self::from_snapshot(self.id, &self.snapshot())
    }
}

impl fmt::Debug for SharedDocument {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SharedDocument")
            .field("id", &self.id)
            .finish_non_exhaustive()
    }
}

/// Decodes `bytes`, or says what was wrong with them: a fixed text, since the decoder's own
/// message can quote what it read. [`update_shape`] has checked their shape and refused what
/// yrs is known to panic on; catching a panic here covers what is not known, where panics
/// unwind.
#[instrument(level = "debug", skip_all, fields(bytes = bytes.len()))]
pub(crate) fn decoded<T: Decode>(bytes: &[u8]) -> Result<T, &'static str> {
    let Ok(read) = catch_unwind(|| T::decode_v1(bytes)) else {
        warn!("the decoder panicked; the bytes are refused");
        return Err("the decoder gave up on the bytes");
    };
    read.map_err(|cause| match cause {
        ReadError::InvalidVarInt => "a variable-length integer is malformed",
        ReadError::EndOfBuffer(_) => "the bytes end early",
        ReadError::UnexpectedValue => "a value is not one the encoding has",
        ReadError::NotEnoughMemory(_) => "a length is larger than memory",
        ReadError::InvalidJSON(_) => "embedded JSON is malformed",
        ReadError::TypeMismatch(_) => "a value has the wrong type",
        ReadError::Malformed(_) => "a block is malformed",
        ReadError::Custom(_) => "the bytes are malformed",
    })
}

#[cfg(test)]
mod tests {
    use super::SharedDocument;
    use crate::{DocumentCursor, DocumentError, DocumentId};
    use fundamental_core::{Error as _, Identifier as _};
    use proptest::prelude::*;
    use std::collections::HashMap;
    use uuid::Uuid;
    use yrs::types::Attrs;
    use yrs::updates::decoder::Decode;
    use yrs::updates::encoder::Encode;
    use yrs::{
        Any, Array, Doc, GetString, Map, MapPrelim, Number, ReadTxn, Text, Transact, Update, Xml,
        XmlElementPrelim, XmlFragment,
    };

    fn id() -> DocumentId {
        DocumentId::from_inner(Uuid::from_u128(7))
    }

    fn document() -> SharedDocument {
        SharedDocument::new(id())
    }

    /// What a writer's editor sends after typing `words` at `at`: the editor is a plain Yjs
    /// document, as a browser holds one.
    fn typed(writer: &Doc, at: u32, words: &str) -> Vec<u8> {
        let before = writer.transact().state_vector();
        writer
            .get_or_insert_text("body")
            .insert(&mut writer.transact_mut(), at, words);
        writer.transact().encode_state_as_update_v1(&before)
    }

    /// The text a reader sees after opening `snapshot` in a Yjs document of their own.
    fn text_of(snapshot: &[u8]) -> String {
        let reader = Doc::new();
        let update = Update::decode_v1(snapshot).expect("a snapshot is an update");
        reader
            .transact_mut()
            .apply_update(update)
            .expect("a snapshot applies");
        reader
            .get_or_insert_text("body")
            .get_string(&reader.transact())
    }

    /// A document two writers typed in, and the updates that made it.
    fn written() -> (SharedDocument, Vec<Vec<u8>>) {
        let (ada, grace) = (Doc::with_client_id(1), Doc::with_client_id(2));
        let log = vec![
            typed(&ada, 0, "ada "),
            typed(&grace, 0, "grace "),
            typed(&ada, 4, "lovelace "),
        ];
        let mut document = document();
        for update in &log {
            document.apply_update(update).expect("a writer's update");
        }
        (document, log)
    }

    /// Bytes from a fixed seed, so a failure repeats.
    fn noise(seed: u64, len: usize) -> Vec<u8> {
        let mut state = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
        (0..len)
            .map(|_| {
                state ^= state << 13;
                state ^= state >> 7;
                state ^= state << 17;
                state.to_le_bytes()[0]
            })
            .collect()
    }

    /// `update` with each byte in turn changed, three ways.
    fn corrupted(update: &[u8]) -> impl Iterator<Item = Vec<u8>> + '_ {
        (0..update.len()).flat_map(move |at| {
            [0x01, 0x7f, 0xff].map(|flip| {
                let mut corrupt = update.to_vec();
                corrupt[at] ^= flip;
                corrupt
            })
        })
    }

    #[test]
    fn an_update_applied_twice_or_in_either_order_gives_the_same_document() {
        let (ada, grace) = (Doc::with_client_id(1), Doc::with_client_id(2));
        let from_ada = typed(&ada, 0, "ada ");
        let from_grace = typed(&grace, 0, "grace ");

        let mut once = document();
        once.apply_update(&from_ada).expect("ada's update");
        once.apply_update(&from_grace).expect("grace's update");

        let mut twice = document();
        for update in [&from_ada, &from_ada, &from_grace, &from_grace] {
            twice.apply_update(update).expect("a repeated update");
        }

        let mut reversed = document();
        reversed.apply_update(&from_grace).expect("grace's update");
        reversed.apply_update(&from_ada).expect("ada's update");

        let text = text_of(&once.snapshot());
        assert!(text == "ada grace " || text == "grace ada ", "{text}");
        assert_eq!(text_of(&twice.snapshot()), text);
        assert_eq!(text_of(&reversed.snapshot()), text);
        assert_eq!(twice.state_vector(), once.state_vector());
        assert_eq!(reversed.state_vector(), once.state_vector());
    }

    #[test]
    fn a_snapshot_opens_as_a_document_without_the_log() {
        let (original, _log) = written();

        let opened = SharedDocument::from_snapshot(id(), &original.snapshot()).expect("a snapshot");

        assert_eq!(text_of(&opened.snapshot()), text_of(&original.snapshot()));
        assert!(text_of(&opened.snapshot()).contains("ada lovelace "));
        assert_eq!(opened.state_vector(), original.state_vector());
        assert_eq!(opened.id(), id());
    }

    #[test]
    fn a_new_document_is_empty() {
        assert_eq!(text_of(&document().snapshot()), "");
    }

    #[test]
    fn bytes_that_are_not_an_update_are_refused_and_change_nothing() {
        let (mut document, log) = written();
        let before = document.snapshot();
        let cut_short = &log[0][..log[0].len() - 1];

        for bytes in [&b""[..], b"not an update", cut_short] {
            let refused = document.apply_update(bytes).expect_err("not an update");

            assert!(
                matches!(refused, DocumentError::NotAnUpdate { bytes: len, .. } if len == bytes.len()),
                "{refused:?}"
            );
            assert_eq!(refused.error_code(), "YRS_001");
            assert_eq!(refused.http_status_code(), 400);
            assert_eq!(document.snapshot(), before);
        }
    }

    #[test]
    fn truncated_random_and_very_long_input_never_panics() {
        let (written, log) = written();
        let whole = written.snapshot();
        let mut inputs: Vec<Vec<u8>> = Vec::new();
        for update in [&whole, &log[2]] {
            inputs.extend((0..update.len()).map(|len| update[..len].to_vec()));
            inputs.extend(corrupted(update));
        }
        inputs.extend((0..2_000).map(|seed| noise(seed, usize::try_from(seed % 96).unwrap_or(0))));
        inputs.push(vec![0xff; 1 << 20]);
        inputs.push(vec![0x00; 1 << 20]);
        inputs.push(noise(1, 1 << 20));
        inputs.push([whole.clone(), noise(2, 1 << 20)].concat());

        for input in &inputs {
            let mut document = SharedDocument::from_snapshot(id(), &whole).expect("a snapshot");
            let before = document.snapshot();
            if let Err(DocumentError::NotAnUpdate { .. }) = document.apply_update(input) {
                assert_eq!(document.snapshot(), before, "{} bytes", input.len());
            }
            let _ = document.update_since(input);
            if let Ok(cursor) = DocumentCursor::from_bytes(input) {
                let _ = document.index_of(&cursor);
            }
            let _ = SharedDocument::from_snapshot(id(), input);
        }
    }

    #[test]
    fn a_count_the_bytes_cannot_hold_is_refused_before_yrs_reads_it() {
        const COUNT: &str = "a count is larger than the bytes left";
        // A count of 2^32 - 1, which yrs reserves room for before it reads one entry.
        let huge = [0xff, 0xff, 0xff, 0xff, 0x0f];
        // One writer, one block of embedded values, the first a map.
        let embedded_map = [&[1, 1, 5, 0, 0x08, 1, 1, b't', 1, 118][..], &huge].concat();
        // No blocks, then a delete set of one writer.
        let delete_set_ranges = [&[0, 1, 5][..], &huge].concat();
        let updates: [&[u8]; 6] = [
            &[0xff, 0xff, 0xff, 0x7f],
            &[&huge[..], &[0; 28]].concat(),
            &[&[1][..], &huge, &[5, 0]].concat(),
            &embedded_map,
            &[&[0][..], &huge].concat(),
            &delete_set_ranges,
        ];

        for update in updates {
            let refused = document().apply_update(update).expect_err("a count");
            assert!(
                matches!(refused, DocumentError::NotAnUpdate { detail: COUNT, .. }),
                "{update:?}: {refused:?}"
            );
        }
        let refused = document().update_since(&huge).expect_err("a count");
        assert!(
            matches!(
                refused,
                DocumentError::NotAStateVector { detail: COUNT, .. }
            ),
            "{refused:?}"
        );
    }

    #[test]
    fn an_update_with_a_client_id_over_53_bits_is_refused_without_reaching_yrs() {
        let among_the_writers = [&[1, 0][..], &OVER_53_BITS, &[0, 0]].concat();
        let in_an_origin = [&[1, 1, 5, 0, 0x84][..], &OVER_53_BITS, &[0, 1, b'a', 0]].concat();
        let in_the_delete_set = [&[0, 1][..], &OVER_53_BITS, &[0]].concat();

        for update in [among_the_writers, in_an_origin, in_the_delete_set] {
            assert_eq!(why_not_an_update(&update), "a client id is over 53 bits");
        }
    }

    #[test]
    fn a_state_vector_with_a_client_id_over_53_bits_is_refused_without_reaching_yrs() {
        let refused = document()
            .update_since(&[&[1][..], &OVER_53_BITS, &[0]].concat())
            .expect_err("a client id");

        assert!(
            matches!(
                refused,
                DocumentError::NotAStateVector {
                    detail: "a client id is over 53 bits",
                    ..
                }
            ),
            "{refused:?}"
        );
    }

    #[test]
    fn an_update_whose_clock_runs_past_32_bits_is_refused_without_reaching_yrs() {
        let in_the_delete_set = [&[0, 1, 5, 1][..], &LAST_CLOCK, &[1]].concat();
        let in_a_writers_blocks = [&[1, 1, 5][..], &LAST_CLOCK, &[0, 1, 0]].concat();

        for update in [in_the_delete_set, in_a_writers_blocks] {
            assert_eq!(why_not_an_update(&update), "a clock runs past 32 bits");
        }
    }

    #[test]
    fn an_embedded_integer_that_runs_on_is_refused_without_reaching_yrs() {
        let update = [&EMBEDDED[..], &[125], &[0xff; 10], &[0, 0]].concat();

        assert_eq!(
            why_not_an_update(&update),
            "a variable-length integer is malformed"
        );
    }

    #[test]
    fn embedded_values_nested_too_deep_are_refused_without_reaching_yrs() {
        let update = [&EMBEDDED[..], &[117, 1].repeat(200_000), &[127, 0]].concat();

        assert_eq!(why_not_an_update(&update), "embedded values nest too deep");
    }

    /// 2^53, one past the largest client id.
    const OVER_53_BITS: [u8; 8] = [0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x10];
    /// The largest clock.
    const LAST_CLOCK: [u8; 5] = [0xff, 0xff, 0xff, 0xff, 0x0f];
    /// One writer, one block of embedded values in the text `t`, up to the first value.
    const EMBEDDED: [u8; 9] = [1, 1, 5, 0, 0x08, 1, 1, b't', 1];

    /// Why an empty document refuses `update` as not an update.
    fn why_not_an_update(update: &[u8]) -> &'static str {
        match document().apply_update(update) {
            Err(DocumentError::NotAnUpdate { detail, .. }) => detail,
            other => panic!("not refused as not an update: {other:?}"),
        }
    }

    /// One edit in a writer's editor: `kind` picks among every content an update carries.
    fn edited(writer: &Doc, kind: u8, words: &str, number: i64) {
        let (body, map, list) = (
            writer.get_or_insert_text("body"),
            writer.get_or_insert_map("map"),
            writer.get_or_insert_array("list"),
        );
        let nodes = writer.get_or_insert_xml_fragment("nodes");
        let value = Any::from(HashMap::from([(
            words.to_owned(),
            Any::from(vec![
                Any::Number(Number::Int(number)),
                Any::Number(Number::Float(0.5)),
                Any::Null,
                Any::Undefined,
                Any::from(number % 2 == 0),
                Any::from(words),
                Any::from(words.as_bytes()),
            ]),
        )]));
        let txn = &mut writer.transact_mut();
        match kind {
            0 => body.insert(txn, 0, words),
            1 => {
                let len = body.len(txn);
                body.insert(txn, len, words);
            }
            2 => {
                map.insert(txn, words, value);
            }
            3 => {
                map.remove(txn, words);
            }
            4 => {
                list.push_back(txn, value);
            }
            5 if list.len(txn) > 0 => list.remove(txn, 0),
            6 => {
                body.insert_embed(txn, 0, value);
            }
            7 => {
                let len = body.len(txn);
                body.format(txn, 0, len, Attrs::from([("bold".into(), true.into())]));
            }
            8 => {
                let node = nodes.push_back(txn, XmlElementPrelim::empty("p"));
                node.insert_attribute(txn, "lang", words);
            }
            9 if nodes.len(txn) > 0 => nodes.remove(txn, 0),
            10 => {
                map.insert(txn, words, MapPrelim::default());
            }
            11 => {
                list.push_back(txn, Doc::new());
            }
            _ => {
                list.push_back(txn, number);
            }
        }
    }

    proptest! {
        #[test]
        fn every_update_a_document_writes_passes_the_check(
            edits in prop::collection::vec((0..3_usize, 0..13_u8, "\\PC{0,6}", any::<i64>()), 0..48),
        ) {
            // The third writer has the largest client id there is.
            let writers = [1, 2, (1 << 53) - 1].map(Doc::with_client_id);
            let mut kept = document();

            for (writer, kind, words, number) in &edits {
                let writer = &writers[*writer];
                // The writer catches up with the others, then edits.
                let behind = writer.transact().state_vector().encode_v1();
                let missing = kept.update_since(&behind);
                prop_assert!(missing.is_ok(), "{missing:?}");
                let missing = Update::decode_v1(&missing.unwrap_or_default()).expect("an update");
                writer.transact_mut().apply_update(missing).expect("what it lacked");

                let before = writer.transact().state_vector();
                edited(writer, *kind, words, *number);
                let update = writer.transact().encode_state_as_update_v1(&before);
                let applied = kept.apply_update(&update);
                prop_assert!(applied.is_ok(), "{applied:?}");
            }

            let opened = SharedDocument::from_snapshot(id(), &kept.snapshot());
            prop_assert!(opened.is_ok(), "{opened:?}");
        }
    }

    #[test]
    fn an_update_that_cannot_join_the_document_is_refused() {
        // Writer 5 types "a" in `t`, then a second block whose parent is that text block.
        let update = [
            1, 2, 5, 0, 0x04, 1, 1, b't', 1, b'a', 0x04, 0, 5, 0, 1, b'b', 0,
        ];

        let refused = document()
            .apply_update(&update)
            .expect_err("a parent that is not a shared type");

        assert!(
            matches!(
                refused,
                DocumentError::UpdateRejected {
                    bytes: 17,
                    writer: 5,
                    clock: 0,
                    kind: 4
                }
            ),
            "{refused:?}"
        );
        assert_eq!(refused.error_code(), "YRS_002");
    }

    #[test]
    fn a_copy_holds_the_document_and_changes_on_its_own() {
        let (original, _log) = written();
        let before = original.state_vector();

        let mut copy = original.copy().expect("a copy");
        assert_eq!(copy.id(), original.id());
        assert_eq!(copy.state_vector(), before);
        assert_eq!(text_of(&copy.snapshot()), text_of(&original.snapshot()));
        copy.apply_update(&typed(&Doc::with_client_id(3), 0, "only the copy "))
            .expect("a writer's update");

        assert_eq!(original.state_vector(), before);
        assert_ne!(copy.state_vector(), before);
    }

    #[test]
    fn the_update_since_a_state_vector_brings_that_copy_up_to_date() {
        let (ahead, log) = written();
        let mut behind = document();
        behind.apply_update(&log[0]).expect("the first update");

        let missing = ahead
            .update_since(&behind.state_vector())
            .expect("a state vector");
        behind.apply_update(&missing).expect("what it lacked");

        assert_eq!(text_of(&behind.snapshot()), text_of(&ahead.snapshot()));
        assert_eq!(behind.state_vector(), ahead.state_vector());
    }

    #[test]
    fn bytes_that_are_not_a_state_vector_are_refused() {
        let refused = document()
            .update_since(&[0xff])
            .expect_err("not a state vector");

        assert!(
            matches!(refused, DocumentError::NotAStateVector { bytes: 1, .. }),
            "{refused:?}"
        );
        assert_eq!(refused.error_code(), "YRS_003");
        assert_eq!(refused.http_status_code(), 400);
    }

    #[test]
    fn debug_shows_the_id_and_no_content() {
        let (document, _log) = written();

        let shown = format!("{document:?}");

        assert!(shown.contains(&id().to_string()), "{shown}");
        for word in ["ada", "lovelace", "grace"] {
            assert!(!shown.contains(word), "{shown}");
        }
    }
}
