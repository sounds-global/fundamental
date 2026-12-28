//! The port's contract, checked against an adapter.

use crate::{DocumentId, DocumentStore, StoreError};
use futures::future::join;

/// The suite every [`DocumentStore`] adapter runs against itself; it asserts rather than
/// returns errors.
pub struct Conformance;

impl Conformance {
    /// Checks `store` against the port's contract. `fresh` gives an id no document of the
    /// store has, each time it is asked, so runs against one database do not meet.
    ///
    /// # Panics
    /// When the store breaks the contract: that is the assertion.
    pub async fn check<S: DocumentStore>(store: &S, mut fresh: impl FnMut() -> DocumentId) {
        an_unknown_document_is_empty(store, fresh()).await;
        the_log_is_numbered_from_one_in_order(store, fresh(), fresh()).await;
        numbers_have_no_gap_when_callers_append_at_once(store, fresh()).await;
        let document = fresh();
        a_snapshot_stands_for_the_updates_up_to_it(store, document).await;
        the_latest_snapshot_is_the_one_kept(store, document).await;
        let (document, other) = (fresh(), fresh());
        a_dropped_unit_of_work_keeps_nothing(store, document, other).await;
        a_committed_unit_of_work_is_kept_whole(store, document, other).await;
        let document = fresh();
        a_trim_removes_only_what_the_snapshot_stands_for(store, document).await;
        the_log_goes_on_after_a_trim(store, document).await;
        trims_at_once_leave_one_valid_log(store, fresh()).await;
    }
}

async fn an_unknown_document_is_empty<S: DocumentStore>(store: &S, document: DocumentId) {
    let stored = store
        .load(document)
        .await
        .expect("an unknown document loads");
    assert_eq!(
        stored.snapshot(),
        None,
        "an unknown document has no snapshot"
    );
    assert!(
        stored.updates().is_empty(),
        "an unknown document has no log"
    );
    assert_eq!(stored.sequence(), 0);
}

async fn the_log_is_numbered_from_one_in_order<S: DocumentStore>(
    store: &S,
    document: DocumentId,
    other: DocumentId,
) {
    for (expected, update) in [(1, &b"first"[..]), (2, b""), (3, b"third")] {
        let given = store.append(document, update).await.expect("an append");
        assert_eq!(given, expected, "an append answers the next number");
    }
    let stored = store.load(document).await.expect("a load");
    assert_eq!(
        stored.updates(),
        [&b"first"[..], b"", b"third"],
        "a load answers the updates as appended, in order"
    );
    assert_eq!(stored.sequence(), 3);

    let given = store.append(other, b"theirs").await.expect("an append");
    assert_eq!(given, 1, "each document is numbered on its own");
    let stored = store.load(document).await.expect("a load");
    assert_eq!(stored.sequence(), 3, "a document's log holds only its own");
}

async fn numbers_have_no_gap_when_callers_append_at_once<S: DocumentStore>(
    store: &S,
    document: DocumentId,
) {
    let caller = |name: u8| async move {
        let mut given = Vec::new();
        for _ in 0..20 {
            given.push(store.append(document, &[name]).await.expect("an append"));
        }
        given
    };
    let (first, second) = join(caller(1), caller(2)).await;

    let stored = store.load(document).await.expect("a load");
    let mut all = Vec::new();
    for (name, given) in [(1, first), (2, second)] {
        for number in &given {
            let at = usize::try_from(*number).expect("a number that fits") - 1;
            assert_eq!(
                stored.updates().get(at).map(Vec::as_slice),
                Some(&[name][..]),
                "the update at a number is the one that was given it"
            );
        }
        all.extend(given);
    }
    all.sort_unstable();
    assert_eq!(
        all,
        (1..=40).collect::<Vec<u64>>(),
        "numbers rise by one with no gap"
    );
}

async fn a_snapshot_stands_for_the_updates_up_to_it<S: DocumentStore>(
    store: &S,
    document: DocumentId,
) {
    for update in [&b"one"[..], b"two", b"three"] {
        store.append(document, update).await.expect("an append");
    }

    let ahead = store.put_snapshot(document, 4, b"ahead").await;
    assert!(
        matches!(ahead, Err(StoreError::SnapshotAhead { up_to: 4, last: 3 })),
        "{ahead:?}"
    );
    let stored = store.load(document).await.expect("a load");
    assert_eq!(stored.snapshot(), None, "a refused snapshot keeps nothing");

    store
        .put_snapshot(document, 2, b"up to two")
        .await
        .expect("a snapshot the log has reached");
    let stored = store.load(document).await.expect("a load");
    assert_eq!(stored.snapshot(), Some(&b"up to two"[..]));
    assert_eq!(stored.snapshot_sequence(), 2);
    assert_eq!(
        stored.updates(),
        [b"three"],
        "a load answers only the updates after the snapshot"
    );
    assert_eq!(stored.sequence(), 3);
}

async fn a_dropped_unit_of_work_keeps_nothing<S: DocumentStore>(
    store: &S,
    document: DocumentId,
    other: DocumentId,
) {
    let mut dropped = store.begin().await.expect("a unit of work");
    for (of, expected) in [(document, 1), (document, 2), (other, 1)] {
        let given = store.append_in(&mut dropped, of, b"dropped").await;
        assert_eq!(
            given.expect("an append in a unit of work"),
            expected,
            "an append in a unit of work answers the number it will have"
        );
    }
    let stored = store.load(document).await.expect("a load");
    assert_eq!(stored.sequence(), 0, "nothing is kept before the commit");
    drop(dropped);
    for of in [document, other] {
        let stored = store.load(of).await.expect("a load");
        assert_eq!(stored.sequence(), 0, "a dropped unit of work keeps nothing");
    }
}

/// Goes on from [`a_dropped_unit_of_work_keeps_nothing`], on the same documents.
async fn a_committed_unit_of_work_is_kept_whole<S: DocumentStore>(
    store: &S,
    document: DocumentId,
    other: DocumentId,
) {
    let mut work = store.begin().await.expect("a unit of work");
    for (of, update) in [
        (document, &b"one"[..]),
        (other, b"theirs"),
        (document, b"two"),
    ] {
        store
            .append_in(&mut work, of, update)
            .await
            .expect("an append in a unit of work");
    }
    store.commit(work).await.expect("a commit");
    let stored = store.load(document).await.expect("a load");
    assert_eq!(
        stored.updates(),
        [b"one", b"two"],
        "a commit keeps every append of the unit of work, numbered from where the log was"
    );
    let stored = store.load(other).await.expect("a load");
    assert_eq!(stored.updates(), [b"theirs"]);

    let given = store.append(document, b"three").await.expect("an append");
    assert_eq!(given, 3, "numbers go on after a unit of work");
}

async fn a_trim_removes_only_what_the_snapshot_stands_for<S: DocumentStore>(
    store: &S,
    document: DocumentId,
) {
    nothing_is_trimmed_without_a_snapshot(store, document).await;
    store
        .put_snapshot(document, 3, b"up to three")
        .await
        .expect("a snapshot of the whole log");
    // An update that comes between the snapshot and the trim is after the snapshot.
    store.append(document, b"four").await.expect("an append");
    let before = store.load(document).await.expect("a load");

    let removed = store.trim(document).await.expect("a trim");
    assert_eq!(
        removed, 3,
        "a trim removes the updates the snapshot stands for"
    );
    let after = store.load(document).await.expect("a load");
    assert_eq!(after, before, "a document loads the same after a trim");
    assert_eq!(after.updates(), [b"four"]);
    assert_eq!(after.sequence(), 4);
}

async fn nothing_is_trimmed_without_a_snapshot<S: DocumentStore>(store: &S, document: DocumentId) {
    let removed = store.trim(document).await.expect("a trim");
    assert_eq!(removed, 0, "an unknown document has nothing to trim");
    for update in [&b"one"[..], b"two", b"three"] {
        store.append(document, update).await.expect("an append");
    }
    let removed = store.trim(document).await.expect("a trim");
    assert_eq!(removed, 0, "without a snapshot nothing is removed");
}

/// Goes on from [`a_trim_removes_only_what_the_snapshot_stands_for`], on the same document.
async fn the_log_goes_on_after_a_trim<S: DocumentStore>(store: &S, document: DocumentId) {
    let removed = store.trim(document).await.expect("a trim");
    assert_eq!(removed, 0, "a second trim finds nothing left");
    let given = store.append(document, b"five").await.expect("an append");
    assert_eq!(given, 5, "numbers go on after a trim");

    let ahead = store.put_snapshot(document, 6, b"ahead").await;
    assert!(
        matches!(ahead, Err(StoreError::SnapshotAhead { up_to: 6, last: 5 })),
        "{ahead:?}"
    );
    store
        .put_snapshot(document, 5, b"up to five")
        .await
        .expect("a snapshot of the whole log");
    let removed = store.trim(document).await.expect("a trim");
    assert_eq!(removed, 2, "a later trim removes what came since");
    let stored = store.load(document).await.expect("a load");
    assert_eq!(stored.snapshot(), Some(&b"up to five"[..]));
    assert!(stored.updates().is_empty());
    assert_eq!(stored.sequence(), 5);
}

async fn trims_at_once_leave_one_valid_log<S: DocumentStore>(store: &S, document: DocumentId) {
    for update in [&b"one"[..], b"two", b"three"] {
        store.append(document, update).await.expect("an append");
    }
    store
        .put_snapshot(document, 2, b"up to two")
        .await
        .expect("a snapshot the log has reached");

    let (first, second) = join(store.trim(document), store.trim(document)).await;
    let removed = first.expect("a trim") + second.expect("a trim");
    assert_eq!(removed, 2, "each update is removed once");
    let stored = store.load(document).await.expect("a load");
    assert_eq!(stored.snapshot_sequence(), 2);
    assert_eq!(stored.updates(), [b"three"]);
}

/// Goes on from [`a_snapshot_stands_for_the_updates_up_to_it`], on the same document.
async fn the_latest_snapshot_is_the_one_kept<S: DocumentStore>(store: &S, document: DocumentId) {
    store
        .put_snapshot(document, 1, b"up to one")
        .await
        .expect("an older snapshot is not an error");
    let stored = store.load(document).await.expect("a load");
    assert_eq!(
        stored.snapshot(),
        Some(&b"up to two"[..]),
        "an older snapshot does not replace the one kept"
    );

    let given = store.append(document, b"four").await.expect("an append");
    assert_eq!(given, 4, "numbers go on after a snapshot");
    store
        .put_snapshot(document, 4, b"up to four")
        .await
        .expect("a snapshot of the whole log");
    let stored = store.load(document).await.expect("a load");
    assert_eq!(stored.snapshot(), Some(&b"up to four"[..]));
    assert!(stored.updates().is_empty());
    assert_eq!(stored.sequence(), 4);
}
