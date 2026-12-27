//! What a store holds of a document is the document: its snapshot and the log after it open as
//! the document that made them.

use fundamental_core::Identifier as _;
use fundamental_yrs::{DocumentId, DocumentStore, MemoryDocumentStore, SharedDocument};
use proptest::prelude::*;
use tokio::runtime::Builder;
use uuid::Uuid;
use yrs::updates::decoder::Decode;
use yrs::{Doc, GetString, ReadTxn, Text, Transact, Update};

/// One edit of a writer: where in their own text, as a share of its length, what they type
/// there and how much they delete after it; then whether a snapshot is taken.
#[derive(Clone, Debug)]
struct Edit {
    writer: usize,
    at: f64,
    words: String,
    delete: u32,
    snapshot: bool,
}

fn edits() -> impl Strategy<Value = Vec<Edit>> {
    let edit = (
        0..3_usize,
        0.0..=1.0,
        "[a-z ]{0,8}",
        0..4_u32,
        any::<bool>(),
    )
        .prop_map(|(writer, at, words, delete, snapshot)| Edit {
            writer,
            at,
            words,
            delete,
            snapshot,
        });
    prop::collection::vec(edit, 0..40)
}

/// What the writer's editor sends for `edit`: a plain Yjs document, as a browser holds one.
fn typed(writer: &Doc, edit: &Edit) -> Vec<u8> {
    let before = writer.transact().state_vector();
    let body = writer.get_or_insert_text("body");
    {
        let mut txn = writer.transact_mut();
        let len = body.len(&txn);
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "a share of a u32 length is within it"
        )]
        let at = (f64::from(len) * edit.at) as u32;
        body.insert(&mut txn, at, &edit.words);
        let after = at + u32::try_from(edit.words.len()).expect("a short string");
        body.remove_range(&mut txn, after, edit.delete.min(len - at));
    }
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

proptest! {
    #[test]
    fn a_document_loaded_from_its_snapshot_and_log_equals_the_one_that_made_them(edits in edits()) {
        let id = DocumentId::from_inner(Uuid::from_u128(7));
        let store = MemoryDocumentStore::new();
        let writers = [1, 2, 3].map(Doc::with_client_id);
        let mut original = SharedDocument::new(id);

        let runtime = Builder::new_current_thread().build().expect("a runtime");
        let stored = runtime.block_on(async {
            for edit in &edits {
                let update = typed(&writers[edit.writer], edit);
                original.apply_update(&update).expect("a writer's update");
                let sequence = store.append(id, &update).await.expect("an append");
                if edit.snapshot {
                    store
                        .put_snapshot(id, sequence, &original.snapshot())
                        .await
                        .expect("a snapshot");
                }
            }
            store.load(id).await.expect("a load")
        });

        let loaded = stored.open(id).expect("what the store holds opens");
        prop_assert_eq!(stored.sequence(), edits.len() as u64);
        prop_assert_eq!(loaded.state_vector(), original.state_vector());
        prop_assert_eq!(text_of(&loaded.snapshot()), text_of(&original.snapshot()));
    }
}
