//! Compaction keeps the log short and loses no word: a snapshot stands for the updates it
//! removes, whatever comes meanwhile, and the hub does it on its own past its policy.

mod support;

use fundamental_yrs::DocumentStore as _;
use fundamental_yrs::hub::{CompactionPolicy, DocumentActor, HubError};
use fundamental_yrs::wire::{ClientMessage, EncodedBytes, ReplyStatus, ServerMessage};
use proptest::prelude::*;
use std::sync::Arc;
use support::{
    Client, Connection, CountingStore, Hub, document, empty_state_vector, hub, hub_built, text_of,
};
use tokio::runtime::Builder;
use tokio::task::yield_now;

/// The text of `document` as the store holds it.
async fn stored_text(store: &CountingStore) -> String {
    let stored = store.stored(document(7)).await;
    text_of(&stored.open(document(7)).expect("it opens").snapshot())
}

/// A hub whose document 7 holds "one two" in two updates, and ada who wrote them.
async fn written() -> (Hub, CountingStore, Client) {
    let (hub, store) = hub();
    let mut ada = Client::new(Some("ada"), 1);
    ada.open(&hub, document(7)).await;
    ada.write(&hub, document(7), "one").await;
    ada.write(&hub, document(7), " two").await;
    (hub, store, ada)
}

/// One edit of a writer: what they type at the end of their own text, whether they delete
/// their text first, and whether the log is compacted after it.
fn edits() -> impl Strategy<Value = Vec<(usize, String, bool, bool)>> {
    let edit = (0..3_usize, "[a-z ]{0,8}", any::<bool>(), any::<bool>());
    prop::collection::vec(edit, 0..40)
}

proptest! {
    #[test]
    fn a_document_loaded_after_compaction_equals_the_one_before_it(edits in edits()) {
        let (hub, store) = hub();
        let writers = [1, 2, 3].map(|writer| Client::new(None, writer));

        let runtime = Builder::new_current_thread().build().expect("a runtime");
        let (before, after, left) = runtime.block_on(async {
            for (writer, words, erase, compact) in &edits {
                let writer = &writers[*writer];
                let updates = [erase.then(|| writer.erased()), Some(writer.typed(words))];
                for update in updates.into_iter().flatten() {
                    let applied = hub.apply(document(7), &update, DocumentActor::Server).await;
                    applied.expect("a writer's update");
                }
                if *compact {
                    hub.compact(document(7)).await.expect("a compaction");
                }
            }
            let before = store.stored(document(7)).await.open(document(7));
            hub.compact(document(7)).await.expect("a compaction");
            let after = store.stored(document(7)).await;
            (before, after.open(document(7)), after.updates().len())
        });

        let (before, after) = (before.expect("it opens"), after.expect("it opens"));
        prop_assert_eq!(left, 0, "the snapshot stands for the whole log");
        prop_assert_eq!(after.state_vector(), before.state_vector());
        prop_assert_eq!(text_of(&after.snapshot()), text_of(&before.snapshot()));
    }
}

#[tokio::test]
async fn an_update_that_arrives_during_compaction_is_after_the_snapshot_in_the_log() {
    let (hub, store, mut ada) = written().await;
    let held = store.hold_snapshots().await;

    let (compacted, ()) = tokio::join!(hub.compact(document(7)), async {
        ada.write(&hub, document(7), " late").await;
        drop(held);
    });

    assert!(matches!(compacted, Ok(2)), "{compacted:?}");
    let stored = store.stored(document(7)).await;
    assert_eq!((stored.snapshot_sequence(), stored.updates().len()), (2, 1));
    assert_eq!(stored_text(&store).await, "one two late");
}

#[tokio::test]
async fn a_compaction_that_stopped_after_its_snapshot_loads_and_the_next_one_finishes_it() {
    let (hub, store, _ada) = written().await;
    let held = store.hold_snapshots().await;
    tokio::select! {
        biased;
        _ = hub.compact(document(7)) => panic!("the compaction is held after its snapshot"),
        () = async {
            while store.stored(document(7)).await.snapshot().is_none() {
                yield_now().await;
            }
        } => {}
    }
    drop(held);
    let stopped = stored_text(&store).await;

    let finished = hub.compact(document(7)).await;

    assert_eq!(stopped, "one two");
    assert!(matches!(finished, Ok(2)), "{finished:?}");
    assert_eq!(stored_text(&store).await, "one two");
}

#[tokio::test]
async fn a_client_that_was_away_during_compaction_catches_up_from_its_state_vector() {
    let (hub, store) = hub();
    let (mut ada, mut grace) = (Client::new(Some("ada"), 1), Client::new(Some("grace"), 2));
    ada.open(&hub, document(7)).await;
    ada.write(&hub, document(7), "one").await;
    ada.reconnect(&hub).await;
    grace.open(&hub, document(7)).await;
    grace.write(&hub, document(7), " two").await;
    hub.compact(document(7)).await.expect("a compaction");
    grace.close(&hub, document(7)).await;

    ada.open(&hub, document(7)).await;

    assert!(store.stored(document(7)).await.updates().is_empty());
    assert_eq!(ada.text(), "one two");
}

#[tokio::test]
async fn a_snapshot_the_app_kept_earlier_opens_unchanged_after_compaction() {
    let (hub, store, mut ada) = written().await;
    hub.compact(document(7)).await.expect("a compaction");
    let stored = store.stored(document(7)).await;
    let kept = stored.snapshot().expect("a snapshot").to_vec();
    ada.write(&hub, document(7), " three").await;

    hub.compact(document(7)).await.expect("a compaction");

    assert_eq!(text_of(&kept), "one two");
    assert_eq!(stored_text(&store).await, "one two three");
}

#[tokio::test]
async fn two_compactions_at_once_leave_one_valid_state() {
    let (hub, store, _ada) = written().await;
    let held = store.hold_snapshots().await;

    // Both write their snapshot before either removes an update.
    let (first, second, ()) =
        tokio::join!(hub.compact(document(7)), hub.compact(document(7)), async {
            drop(held);
        });

    let removed = first.expect("a compaction") + second.expect("a compaction");
    assert_eq!(removed, 2, "each update is removed once");
    let stored = store.stored(document(7)).await;
    assert_eq!((stored.snapshot_sequence(), stored.updates().len()), (2, 0));
    assert_eq!(stored_text(&store).await, "one two");
}

#[tokio::test]
async fn a_log_below_the_policy_is_not_touched() {
    let (hub, store) = hub_built(|hub| hub.compaction(CompactionPolicy::default().max_updates(2)));
    let mut ada = Client::new(Some("ada"), 1);
    ada.open(&hub, document(7)).await;

    ada.write(&hub, document(7), "one").await;
    ada.write(&hub, document(7), " two").await;

    let stored = store.stored(document(7)).await;
    assert_eq!((stored.snapshot(), stored.updates().len()), (None, 2));
}

#[tokio::test]
async fn the_hub_compacts_after_the_update_that_takes_the_log_past_the_policy() {
    let (hub, store) = hub_built(|hub| hub.compaction(CompactionPolicy::default().max_updates(2)));
    let mut ada = Client::new(Some("ada"), 1);
    ada.open(&hub, document(7)).await;
    ada.write(&hub, document(7), "one").await;
    ada.write(&hub, document(7), " two").await;

    ada.write(&hub, document(7), " three").await;

    let stored = store.stored(document(7)).await;
    assert_eq!((stored.snapshot_sequence(), stored.updates().len()), (3, 0));
    assert_eq!(stored_text(&store).await, "one two three");
}

#[tokio::test]
async fn the_hub_compacts_a_log_that_holds_more_bytes_than_the_policy() {
    let (hub, store) = hub_built(|hub| hub.compaction(CompactionPolicy::default().max_bytes(8)));
    let mut ada = Client::new(Some("ada"), 1);
    ada.open(&hub, document(7)).await;

    ada.write(&hub, document(7), "more than eight bytes").await;

    assert_eq!(store.stored(document(7)).await.snapshot_sequence(), 1);
}

#[tokio::test]
async fn a_log_that_was_long_when_the_document_loaded_is_compacted_at_its_next_update() {
    let (hub, store) = hub_built(|hub| hub.compaction(CompactionPolicy::default().max_updates(2)));
    let writer = Client::new(None, 9);
    for words in ["one", " two", " three"] {
        let update = writer.typed(words);
        store.append(document(7), &update).await.expect("an append");
    }
    let mut ada = Client::new(Some("ada"), 1);
    ada.open(&hub, document(7)).await;

    ada.write(&hub, document(7), " four").await;

    assert_eq!(store.stored(document(7)).await.snapshot_sequence(), 4);
}

#[tokio::test]
async fn the_sender_is_acknowledged_before_the_log_is_compacted() {
    let (hub, store) = hub_built(|hub| hub.compaction(CompactionPolicy::default().max_updates(0)));
    let ada = Arc::new(Connection::new(Some("ada"), 16));
    let state_vector = EncodedBytes::encode(&empty_state_vector());
    let open = ClientMessage::Open {
        request_id: 1,
        document: document(7),
        state_vector,
    };
    hub.handle(&ada, open).await;
    ada.received().expect("the open's answer");
    let update = ClientMessage::Update {
        request_id: 2,
        document: document(7),
        update: EncodedBytes::encode(&Client::new(None, 1).typed("words")),
    };
    let held = store.hold_snapshots().await;

    let ((), answered_meanwhile) = tokio::join!(hub.handle(&ada, update), async {
        let answer = ada.received();
        drop(held);
        answer
    });

    let acknowledged = ServerMessage::answer(2, ReplyStatus::Acknowledged);
    assert_eq!(answered_meanwhile, Some(acknowledged));
    assert_eq!(store.stored(document(7)).await.snapshot_sequence(), 1);
}

#[tokio::test]
async fn a_compaction_the_store_fails_for_is_reported_and_loses_nothing() {
    let (hub, store, _ada) = written().await;
    store.set_unavailable(true);

    let compacted = hub.compact(document(7)).await;

    store.set_unavailable(false);
    assert!(
        matches!(compacted, Err(HubError::Store(_))),
        "{compacted:?}"
    );
    assert_eq!(stored_text(&store).await, "one two");
}
