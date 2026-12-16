//! The transaction cases, run on the memory database's transactions and on YugabyteDB's.
//!
//! A refusal is handed back: the two name it by different variants and codes.

use fundamental_core::model::SqlDb;
use fundamental_db::{
    DatabaseError, IsolationLevel, KeyedRepositoryTransaction, RepositoryTransaction as _,
    Transaction as _, TransactionOptions, TransactionScope as _, Transactional,
};
use fundamental_sql::ViolatedConstraint;
use uuid::Uuid;

use super::{Note, Notes, holding};

/// A database that opens transactions writing [`Note`]s.
pub trait Transactions:
    Transactional<SqlDb, Transaction: KeyedRepositoryTransaction<Note, SqlDb, Id = Uuid>>
{
}

impl<D> Transactions for D where
    D: Transactional<SqlDb, Transaction: KeyedRepositoryTransaction<Note, SqlDb, Id = Uuid>>
{
}

async fn begun<D: Transactions>(database: &D) -> D::Transaction {
    database
        .begin(IsolationLevel::Serializable)
        .await
        .expect("begin")
}

pub async fn a_committed_write_is_seen_outside(database: impl Transactions, notes: impl Notes) {
    let note = Note::new("kept", 1);
    let mut tx = begun(&database).await;
    tx.insert(&note).await.expect("insert");
    tx.commit().await.expect("commit");
    assert_eq!(notes.find(&note.id).await.expect("find"), Some(note));
}

pub async fn a_rolled_back_write_leaves_no_row(database: impl Transactions, notes: impl Notes) {
    let note = Note::new("gone", 1);
    let mut tx = begun(&database).await;
    tx.insert(&note).await.expect("insert");
    tx.rollback().await.expect("rollback");
    assert_eq!(notes.find(&note.id).await.expect("find"), None);
}

pub async fn a_transaction_dropped_uncommitted_leaves_no_row(
    database: impl Transactions,
    notes: impl Notes,
) {
    let note = Note::new("dropped", 1);
    {
        let mut tx = begun(&database).await;
        tx.insert(&note).await.expect("insert");
    }
    assert_eq!(notes.find(&note.id).await.expect("find"), None);
}

pub async fn a_transaction_reads_its_own_writes_and_no_one_else_does_until_it_commits(
    database: impl Transactions,
    notes: impl Notes,
) {
    let note = Note::new("mine", 1);
    let mut tx = begun(&database).await;
    tx.insert(&note).await.expect("insert");
    assert_eq!(tx.find(&note.id).await.expect("find"), Some(note.clone()));
    assert!(tx.exists(&note.id).await.expect("exists"));
    assert_eq!(notes.find(&note.id).await.expect("find"), None);
    tx.commit().await.expect("commit");
    assert_eq!(notes.find(&note.id).await.expect("find"), Some(note));
}

pub async fn an_update_an_upsert_and_a_delete_commit_together(
    database: impl Transactions,
    notes: impl Notes,
) {
    let [changed, deleted] =
        holding(&notes, [Note::new("before", 1), Note::new("doomed", 2)]).await;
    let added = Note::new("added", 3);
    let after = Note {
        title: "after".to_owned(),
        ..changed.clone()
    };
    let mut tx = begun(&database).await;
    tx.update(&after).await.expect("update");
    tx.upsert(&added).await.expect("upsert");
    assert!(tx.delete(&deleted.id).await.expect("delete"));
    assert_eq!(held(&notes, changed.id).await, Some(changed.clone()));
    tx.commit().await.expect("commit");
    are_held(
        &notes,
        [
            (changed.id, Some(after)),
            (added.id, Some(added)),
            (deleted.id, None),
        ],
    )
    .await;
}

/// Asserts what `notes` holds under each id.
async fn are_held<const N: usize>(notes: &impl Notes, rows: [(Uuid, Option<Note>); N]) {
    for (id, row) in rows {
        assert_eq!(held(notes, id).await, row);
    }
}

async fn held(notes: &impl Notes, id: Uuid) -> Option<Note> {
    notes.find(&id).await.expect("find")
}

pub async fn a_second_row_of_one_key_is_refused_inside_a_transaction(
    database: impl Transactions,
) -> DatabaseError {
    let note = Note::new("first", 1);
    let mut tx = begun(&database).await;
    tx.insert(&note).await.expect("insert");
    let refused = tx.insert(&note).await.expect_err("the key is taken");
    let violated = ViolatedConstraint::of(&refused).expect("a violated constraint");
    assert!(violated.is_unique("conformance_notes_pkey"), "{violated:?}");
    refused
}

pub async fn an_insert_if_absent_leaves_a_held_key_untouched(
    database: impl Transactions,
    notes: impl Notes,
) {
    let [held] = holding(&notes, [Note::new("held", 1)]).await;
    let mut tx = begun(&database).await;
    let again = Note {
        title: "other".to_owned(),
        ..held.clone()
    };
    assert_eq!(tx.insert_if_absent(&again).await.expect("insert"), None);
    let fresh = Note::new("fresh", 2);
    assert_eq!(
        tx.insert_if_absent(&fresh).await.expect("insert"),
        Some(fresh.clone())
    );
    tx.commit().await.expect("commit");
    assert_eq!(notes.find(&held.id).await.expect("find"), Some(held));
    assert_eq!(notes.find(&fresh.id).await.expect("find"), Some(fresh));
}

pub async fn a_read_only_transaction_refuses_a_write(database: impl Transactions) -> DatabaseError {
    let mut tx = database
        .begin_with(TransactionOptions::new(IsolationLevel::Serializable).read_only())
        .await
        .expect("begin");
    tx.insert(&Note::new("no", 1)).await.expect_err("read-only")
}

pub async fn a_savepoint_never_opened_is_refused(database: impl Transactions) -> DatabaseError {
    let mut tx = begun(&database).await;
    tx.rollback_to_savepoint("never_opened")
        .await
        .expect_err("no such savepoint")
}
