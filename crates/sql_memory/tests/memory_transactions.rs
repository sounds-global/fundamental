//! A memory transaction keeps its writes its own until it commits.

use fundamental_core::Error as _;
use fundamental_core::secrets::{Secret, SecretString};
use fundamental_db::{
    DatabaseError, Filter, IsolationLevel, KeyedRepository as _, KeyedRepositoryTransaction,
    QueryBuilder, Repository as _, RepositorySoftDelete as _, RepositoryTransaction as _,
    RepositoryTransactionQuery as _, RepositoryTransactionSoftDelete, Transaction as _,
    TransactionOptions, TransactionScope as _, Transactional as _,
};
use fundamental_sql_memory::{MemoryDatabase, MemoryTransaction};
use uuid::Uuid;

/// A row keyed by one column.
#[derive(Clone, Debug, PartialEq, fundamental_macros::Model)]
#[model(sql, table = "memory_tx_notes")]
struct Note {
    #[model(id)]
    id: Uuid,
    title: String,
}

fn note(title: &str) -> Note {
    Note {
        id: Uuid::new_v4(),
        title: title.to_owned(),
    }
}

/// A soft-deleted row.
#[derive(Clone, Debug, PartialEq, fundamental_macros::Model)]
#[model(sql, table = "memory_tx_drafts", soft_delete)]
struct Draft {
    #[model(id)]
    id: Uuid,
}

fn assert_refused_as_a_query(refused: &DatabaseError) {
    assert!(
        matches!(refused, DatabaseError::Query { .. }),
        "{refused:?}"
    );
    assert_eq!(refused.error_code(), "DB_002");
    assert_eq!(refused.http_status_code(), 500);
}

async fn read_only(database: &MemoryDatabase) -> MemoryTransaction {
    database
        .begin_with(TransactionOptions::new(IsolationLevel::Serializable).read_only())
        .await
        .expect("begin")
}

async fn begun(database: &MemoryDatabase) -> MemoryTransaction {
    database
        .begin(IsolationLevel::Serializable)
        .await
        .expect("begin")
}

async fn held(database: &MemoryDatabase, id: Uuid) -> Option<Note> {
    database.repository::<Note>().find(&id).await.expect("find")
}

#[tokio::test]
async fn a_committed_write_is_seen_by_every_clone() {
    let database = MemoryDatabase::new();
    let row = note("kept");
    let mut tx = begun(&database).await;
    tx.insert(&row).await.expect("insert");
    tx.commit().await.expect("commit");
    assert_eq!(held(&database.clone(), row.id).await, Some(row));
}

#[tokio::test]
async fn a_rolled_back_write_leaves_no_row() {
    let database = MemoryDatabase::new();
    let row = note("gone");
    let mut tx = begun(&database).await;
    tx.insert(&row).await.expect("insert");
    tx.rollback().await.expect("rollback");
    assert_eq!(held(&database, row.id).await, None);
}

#[tokio::test]
async fn a_transaction_dropped_uncommitted_leaves_no_row() {
    let database = MemoryDatabase::new();
    let row = note("dropped");
    {
        let mut tx = begun(&database).await;
        tx.insert(&row).await.expect("insert");
    }
    assert_eq!(held(&database, row.id).await, None);
}

#[tokio::test]
async fn a_transaction_reads_its_own_writes_and_no_one_else_does_until_it_commits() {
    let database = MemoryDatabase::new();
    let row = note("mine");
    let mut tx = begun(&database).await;
    tx.insert(&row).await.expect("insert");
    let read: Option<Note> = tx.find(&row.id).await.expect("find");
    assert_eq!(read, Some(row.clone()));
    assert!(
        KeyedRepositoryTransaction::<Note, _>::exists(&mut tx, &row.id)
            .await
            .expect("exists")
    );
    assert_eq!(held(&database.clone(), row.id).await, None);
    tx.commit().await.expect("commit");
    assert_eq!(held(&database, row.id).await, Some(row));
}

#[tokio::test]
async fn an_update_an_upsert_and_a_delete_commit_together() {
    let database = MemoryDatabase::new();
    let notes = database.repository::<Note>();
    let changed = notes.insert(&note("before")).await.expect("insert");
    let deleted = notes.insert(&note("doomed")).await.expect("insert");
    let added = note("added");
    let mut tx = begun(&database).await;
    let after = Note {
        title: "after".to_owned(),
        ..changed.clone()
    };
    tx.update(&after).await.expect("update");
    tx.upsert(&added).await.expect("upsert");
    assert!(
        KeyedRepositoryTransaction::<Note, _>::delete(&mut tx, &deleted.id)
            .await
            .expect("delete")
    );
    assert_eq!(held(&database, changed.id).await, Some(changed.clone()));
    tx.commit().await.expect("commit");
    assert_eq!(held(&database, changed.id).await, Some(after));
    assert_eq!(held(&database, added.id).await, Some(added));
    assert_eq!(held(&database, deleted.id).await, None);
}

#[tokio::test]
async fn a_second_row_of_one_key_is_refused_inside_a_transaction() {
    let database = MemoryDatabase::new();
    let row = note("first");
    let mut tx = begun(&database).await;
    tx.insert(&row).await.expect("insert");
    let refused = tx.insert(&row).await.expect_err("the key is taken");
    assert!(matches!(refused, DatabaseError::ConstraintViolation { .. }));
    assert_eq!(refused.error_code(), "DB_003");
}

#[tokio::test]
async fn an_insert_if_absent_leaves_a_held_key_untouched() {
    let database = MemoryDatabase::new();
    let row = database
        .repository::<Note>()
        .insert(&note("held"))
        .await
        .expect("insert");
    let mut tx = begun(&database).await;
    let again = Note {
        title: "other".to_owned(),
        ..row.clone()
    };
    assert_eq!(tx.insert_if_absent(&again).await.expect("insert"), None);
    let fresh = note("fresh");
    assert_eq!(
        tx.insert_if_absent(&fresh).await.expect("insert"),
        Some(fresh.clone())
    );
    tx.commit().await.expect("commit");
    assert_eq!(held(&database, row.id).await, Some(row));
    assert_eq!(held(&database, fresh.id).await, Some(fresh));
}

#[tokio::test]
async fn a_commit_is_refused_when_its_rows_were_written_outside_it() {
    let database = MemoryDatabase::new();
    let mine = note("mine");
    let theirs = note("theirs");
    let mut tx = begun(&database).await;
    tx.insert(&mine).await.expect("insert");
    database
        .repository::<Note>()
        .insert(&theirs)
        .await
        .expect("insert outside");
    let refused = tx.commit().await.expect_err("a conflicting commit");
    assert!(matches!(refused, DatabaseError::Transaction { .. }));
    assert_eq!(refused.error_code(), "DB_005");
    assert!(refused.is_retryable());
    assert_eq!(held(&database, mine.id).await, None);
    assert_eq!(held(&database, theirs.id).await, Some(theirs));
}

#[tokio::test]
async fn a_read_only_transaction_refuses_a_write() {
    let database = MemoryDatabase::new();
    let mut tx = read_only(&database).await;
    let refused = tx.insert(&note("no")).await.expect_err("read-only");
    assert_refused_as_a_query(&refused);
}

#[tokio::test]
async fn a_read_only_transaction_refuses_to_delete_restore_or_purge() {
    let database = MemoryDatabase::new();
    let drafts = database.repository::<Draft>();
    let live = drafts
        .insert(&Draft { id: Uuid::new_v4() })
        .await
        .expect("insert");
    let gone = drafts
        .insert(&Draft { id: Uuid::new_v4() })
        .await
        .expect("insert");
    assert!(drafts.soft_delete(&gone.id).await.expect("soft delete"));
    let mut tx = read_only(&database).await;
    let all = QueryBuilder::<Draft, _>::new();
    for refused in [
        tx.delete_where(&all).await.map(drop),
        RepositoryTransactionSoftDelete::<Draft, _>::soft_delete(&mut tx, &live.id)
            .await
            .map(drop),
        RepositoryTransactionSoftDelete::<Draft, _>::restore(&mut tx, &gone.id)
            .await
            .map(drop),
        RepositoryTransactionSoftDelete::<Draft, _>::purge(&mut tx, &live.id)
            .await
            .map(drop),
    ] {
        assert_refused_as_a_query(&refused.expect_err("read-only"));
    }
    tx.commit().await.expect("commit");
    assert_eq!(drafts.find(&live.id).await.expect("find"), Some(live));
    assert_eq!(drafts.find(&gone.id).await.expect("find"), None);
    let kept = drafts.find_with_deleted(&gone.id).await.expect("find");
    assert_eq!(kept, Some(gone));
}

#[tokio::test]
async fn a_savepoint_is_refused() {
    let database = MemoryDatabase::new();
    let mut tx = begun(&database).await;
    for refused in [
        tx.savepoint("before").await,
        tx.rollback_to_savepoint("before").await,
        tx.release_savepoint("before").await,
    ] {
        assert_eq!(refused.expect_err("no savepoints").error_code(), "DB_002");
    }
}

#[tokio::test]
async fn an_update_by_filter_is_refused_as_it_is_outside_a_transaction() {
    let database = MemoryDatabase::new();
    let notes = database.repository::<Note>();
    let row = notes.insert(&note("kept")).await.expect("insert");
    let query = notes.query().filter(Filter::eq("id", row.id));
    let updates = [("title".to_owned(), "changed".into())];
    let outside = fundamental_db::QueryExecutor::update_where(&notes, &query, &updates)
        .await
        .expect_err("refused outside");
    let mut tx = begun(&database).await;
    let inside = tx
        .update_where(&query, &updates)
        .await
        .expect_err("refused inside");
    assert_refused_as_a_query(&inside);
    assert_eq!(inside.to_string(), outside.to_string());
    tx.commit().await.expect("commit");
    assert_eq!(held(&database, row.id).await, Some(row));
}

/// A row with a column encrypted at rest.
#[derive(Clone, Debug, fundamental_macros::Model)]
#[model(sql, table = "memory_tx_accounts")]
struct Account {
    #[model(id)]
    id: Uuid,
    #[model(encrypted = "pii")]
    token: SecretString,
}

#[tokio::test]
async fn a_secret_column_is_refused_inside_a_transaction() {
    let database = MemoryDatabase::new();
    let account = Account {
        id: Uuid::new_v4(),
        token: Secret::new("sk-test".to_owned()),
    };
    let mut tx = begun(&database).await;
    let refused = tx.insert(&account).await.expect_err("no secrets");
    assert!(matches!(refused, DatabaseError::Configuration { .. }));
}
