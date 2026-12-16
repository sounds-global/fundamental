//! The memory repositories pass the conformance suite YugabyteDB's pass.

mod support;

use fundamental_core::Error as _;
use fundamental_core::secrets::{Secret, SecretString};
use fundamental_db::{DatabaseError, RepositorySoftDelete as _};
use fundamental_sql_memory::{MemoryDatabase, MemoryRepository};
use support::{Draft, Entry, Note, Piece, Slugged, transactions};
use uuid::Uuid;

/// An empty database, and its notes to read outside a transaction.
fn noted() -> (MemoryDatabase, MemoryRepository<Note>) {
    let database = MemoryDatabase::new();
    let notes = database.repository();
    (database, notes)
}

#[track_caller]
fn assert_refused_as_a_query(refused: &DatabaseError) {
    assert!(
        matches!(refused, DatabaseError::Query { .. }),
        "{refused:?}"
    );
    assert_eq!(refused.error_code(), "DB_002");
    assert_eq!(refused.http_status_code(), 500);
}

#[tokio::test]
async fn a_row_inserted_is_found_by_its_id() {
    support::a_row_inserted_is_found_by_its_id(MemoryDatabase::new().repository::<Note>()).await;
}

#[tokio::test]
async fn a_second_row_of_one_key_is_refused_as_its_primary_key() {
    support::a_second_row_of_one_key_is_refused_as_its_primary_key(
        MemoryDatabase::new().repository::<Note>(),
    )
    .await;
}

#[tokio::test]
async fn an_update_replaces_the_row_its_key_names() {
    support::an_update_replaces_the_row_its_key_names(MemoryDatabase::new().repository::<Note>())
        .await;
}

#[tokio::test]
async fn an_upsert_writes_a_row_or_replaces_the_one_its_key_names() {
    support::an_upsert_writes_a_row_or_replaces_the_one_its_key_names(
        MemoryDatabase::new().repository::<Note>(),
    )
    .await;
}

#[tokio::test]
async fn a_row_deleted_is_gone_and_said_once() {
    support::a_row_deleted_is_gone_and_said_once(MemoryDatabase::new().repository::<Note>()).await;
}

#[tokio::test]
async fn a_query_keeps_the_rows_a_comparison_matches() {
    support::a_query_keeps_the_rows_a_comparison_matches(
        MemoryDatabase::new().repository::<Note>(),
    )
    .await;
}

#[tokio::test]
async fn a_query_keeps_the_rows_a_set_a_null_or_a_pattern_matches() {
    support::a_query_keeps_the_rows_a_set_a_null_or_a_pattern_matches(
        MemoryDatabase::new().repository::<Note>(),
    )
    .await;
}

#[tokio::test]
async fn a_query_keeps_the_rows_a_combination_matches() {
    support::a_query_keeps_the_rows_a_combination_matches(
        MemoryDatabase::new().repository::<Note>(),
    )
    .await;
}

#[tokio::test]
async fn a_query_reads_its_rows_in_order_a_page_at_a_time() {
    support::a_query_reads_its_rows_in_order_a_page_at_a_time(
        MemoryDatabase::new().repository::<Note>(),
    )
    .await;
}

#[tokio::test]
async fn a_null_sorts_last_going_up_and_first_going_down() {
    support::a_null_sorts_last_going_up_and_first_going_down(
        MemoryDatabase::new().repository::<Note>(),
    )
    .await;
}

#[tokio::test]
async fn a_count_counts_every_row_its_filters_keep() {
    support::a_count_counts_every_row_its_filters_keep(MemoryDatabase::new().repository::<Note>())
        .await;
}

#[tokio::test]
async fn a_row_deleted_softly_is_read_only_when_asked_for() {
    support::a_row_deleted_softly_is_read_only_when_asked_for(
        MemoryDatabase::new().repository::<Draft>(),
    )
    .await;
}

#[tokio::test]
async fn a_row_deleted_softly_is_restored_or_purged() {
    support::a_row_deleted_softly_is_restored_or_purged(
        MemoryDatabase::new().repository::<Draft>(),
    )
    .await;
}

#[tokio::test]
async fn a_delete_by_filter_removes_the_rows_it_keeps() {
    support::a_delete_by_filter_removes_the_rows_it_keeps(
        MemoryDatabase::new().repository::<Note>(),
    )
    .await;
}

#[tokio::test]
async fn a_row_is_one_organisations_by_its_leading_key() {
    support::a_row_is_one_organisations_by_its_leading_key(
        MemoryDatabase::new().repository::<Entry>(),
    )
    .await;
}

#[tokio::test]
async fn a_read_across_leading_keys_sees_every_organisations_rows() {
    support::a_read_across_leading_keys_sees_every_organisations_rows(
        MemoryDatabase::new().repository::<Entry>(),
    )
    .await;
}

#[tokio::test]
async fn a_row_reads_back_with_every_value_it_was_written_with() {
    support::a_row_reads_back_with_every_value_it_was_written_with(
        MemoryDatabase::new().repository::<Piece>(),
    )
    .await;
}

#[tokio::test]
async fn a_column_the_table_lacks_is_refused() {
    support::a_column_the_table_lacks_is_refused(MemoryDatabase::new().repository::<Note>()).await;
}

#[tokio::test]
async fn an_update_by_filter_is_refused_for_rows_held_whole() {
    use fundamental_db::{Filter, QueryExecutor as _, Repository as _};
    let notes = MemoryDatabase::new().repository::<Note>();
    notes.insert(&Note::new("a", 1)).await.expect("insert");
    let query = notes.query().filter(Filter::eq("rank", 1));
    let refused = notes
        .update_where(&query, &[("rank".to_owned(), 2.into())])
        .await;
    assert!(
        refused.is_err(),
        "the memory database holds models, not columns"
    );
}

/// A row whose unique index holds only the rows of a condition the memory database cannot read.
#[derive(Clone, Debug, PartialEq, fundamental_macros::Model)]
#[model(
    sql,
    table = "memory_ranked",
    index(name = "memory_ranked_high", columns = ["title asc"], unique, partial = "rank > 2")
)]
struct Ranked {
    #[model(id)]
    id: Uuid,
    title: String,
    rank: i64,
}

#[test]
fn a_model_lists_its_index_as_unique_and_partial() {
    use fundamental_core::model::{IndexDef, SqlModel};
    assert_eq!(
        <Ranked as SqlModel>::INDEXES,
        [IndexDef::new("memory_ranked_high", &["title"])
            .unique()
            .with_condition("rank > 2")]
    );
}

#[tokio::test]
async fn a_unique_index_it_cannot_read_refuses_the_model_at_its_first_write() {
    use fundamental_db::Repository as _;
    let ranked = MemoryDatabase::new().repository::<Ranked>();
    let row = Ranked {
        id: Uuid::new_v4(),
        title: "a".to_owned(),
        rank: 1,
    };
    let refused = ranked.insert(&row).await;
    assert!(
        refused.is_err(),
        "an index held loosely would answer unlike the database"
    );
}

#[tokio::test]
async fn a_database_hands_out_each_models_repository() {
    support::a_database_hands_out_each_models_repository(MemoryDatabase::new()).await;
}

#[tokio::test]
async fn a_transaction_writes_two_models_or_neither() {
    support::a_transaction_writes_two_models_or_neither(MemoryDatabase::new()).await;
}

#[tokio::test]
async fn a_unique_index_refuses_a_second_row_of_its_columns() {
    support::a_unique_index_refuses_a_second_row_of_its_columns(
        MemoryDatabase::new().repository::<Slugged>(),
    )
    .await;
}

#[tokio::test]
async fn a_unique_index_holds_the_rows_its_condition_keeps_and_no_null() {
    support::a_unique_index_holds_the_rows_its_condition_keeps_and_no_null(
        MemoryDatabase::new().repository::<Slugged>(),
    )
    .await;
}

#[tokio::test]
async fn a_filter_its_column_cannot_take_is_refused() {
    support::a_filter_its_column_cannot_take_is_refused(MemoryDatabase::new().repository::<Note>())
        .await;
}

#[tokio::test]
async fn a_flag_a_day_and_a_moment_take_only_their_own_values() {
    support::a_flag_a_day_and_a_moment_take_only_their_own_values(
        MemoryDatabase::new().repository::<Piece>(),
    )
    .await;
}

#[tokio::test]
async fn a_moment_reads_back_to_the_microsecond_it_is_kept_at() {
    support::a_moment_reads_back_to_the_microsecond_it_is_kept_at(
        MemoryDatabase::new().repository::<Piece>(),
    )
    .await;
}

#[tokio::test]
async fn a_transaction_queries_committed_rows_and_its_own_writes() {
    let database = MemoryDatabase::new();
    let notes = database.repository::<Note>();
    support::a_transaction_queries_committed_rows_and_its_own_writes(database, notes).await;
}

#[tokio::test]
async fn a_transaction_deletes_by_filter_for_itself_until_it_commits() {
    let database = MemoryDatabase::new();
    let notes = database.repository::<Note>();
    support::a_transaction_deletes_by_filter_for_itself_until_it_commits(database, notes).await;
}

#[tokio::test]
async fn a_transaction_soft_deletes_restores_and_purges() {
    let database = MemoryDatabase::new();
    let drafts = database.repository::<Draft>();
    support::a_transaction_soft_deletes_restores_and_purges(database, drafts).await;
}

#[tokio::test]
async fn a_transaction_refuses_to_soft_delete_a_model_that_is_not_soft_deleted() {
    let database = MemoryDatabase::new();
    let notes = database.repository::<Note>();
    let inside = support::a_transaction_refuses_to_soft_delete_a_model_that_is_not_soft_deleted(
        database,
        notes.clone(),
    )
    .await;
    let id = Uuid::new_v4();
    let outside = [
        notes.soft_delete(&id).await.expect_err("refused outside"),
        notes.restore(&id).await.expect_err("refused outside"),
    ];
    for (inside, outside) in inside.iter().zip(&outside) {
        assert_refused_as_a_query(inside);
        assert_eq!(inside.to_string(), outside.to_string());
    }
}

#[tokio::test]
async fn a_checked_translation_reads_back_as_written() {
    support::a_checked_translation_reads_back_as_written(
        MemoryDatabase::new().repository::<Piece>(),
    )
    .await;
}

#[tokio::test]
async fn a_committed_write_is_seen_outside() {
    let (database, notes) = noted();
    transactions::a_committed_write_is_seen_outside(database, notes).await;
}

#[tokio::test]
async fn a_rolled_back_write_leaves_no_row() {
    let (database, notes) = noted();
    transactions::a_rolled_back_write_leaves_no_row(database, notes).await;
}

#[tokio::test]
async fn a_transaction_dropped_uncommitted_leaves_no_row() {
    let (database, notes) = noted();
    transactions::a_transaction_dropped_uncommitted_leaves_no_row(database, notes).await;
}

#[tokio::test]
async fn a_transaction_reads_its_own_writes_and_no_one_else_does_until_it_commits() {
    let (database, notes) = noted();
    transactions::a_transaction_reads_its_own_writes_and_no_one_else_does_until_it_commits(
        database, notes,
    )
    .await;
}

#[tokio::test]
async fn an_update_an_upsert_and_a_delete_commit_together() {
    let (database, notes) = noted();
    transactions::an_update_an_upsert_and_a_delete_commit_together(database, notes).await;
}

#[tokio::test]
async fn a_second_row_of_one_key_is_refused_inside_a_transaction() {
    let refused = transactions::a_second_row_of_one_key_is_refused_inside_a_transaction(
        MemoryDatabase::new(),
    )
    .await;
    assert!(matches!(refused, DatabaseError::ConstraintViolation { .. }));
    assert_eq!(refused.error_code(), "DB_003");
    assert_eq!(refused.http_status_code(), 409);
}

#[tokio::test]
async fn an_insert_if_absent_leaves_a_held_key_untouched() {
    let (database, notes) = noted();
    transactions::an_insert_if_absent_leaves_a_held_key_untouched(database, notes).await;
}

#[tokio::test]
async fn a_read_only_transaction_refuses_a_write() {
    let refused =
        transactions::a_read_only_transaction_refuses_a_write(MemoryDatabase::new()).await;
    assert_refused_as_a_query(&refused);
}

/// Memory only: the writes by filter and by soft delete are refused too.
#[tokio::test]
async fn a_read_only_transaction_refuses_to_delete_restore_or_purge() {
    use fundamental_db::{
        IsolationLevel, KeyedRepository as _, QueryBuilder, Repository as _,
        RepositoryTransactionQuery as _, RepositoryTransactionSoftDelete, Transaction as _,
        TransactionOptions, Transactional as _,
    };
    let database = MemoryDatabase::new();
    let drafts = database.repository::<Draft>();
    let live = drafts.insert(&Draft::new("live")).await.expect("insert");
    let gone = drafts.insert(&Draft::new("gone")).await.expect("insert");
    assert!(drafts.soft_delete(&gone.id).await.expect("soft delete"));
    let mut tx = database
        .begin_with(TransactionOptions::new(IsolationLevel::Serializable).read_only())
        .await
        .expect("begin");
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
async fn a_savepoint_never_opened_is_refused() {
    let refused = transactions::a_savepoint_never_opened_is_refused(MemoryDatabase::new()).await;
    assert_refused_as_a_query(&refused);
}

/// Memory only: YugabyteDB keeps savepoints, the memory database refuses to open one.
#[tokio::test]
async fn a_savepoint_is_not_opened() {
    use fundamental_db::{IsolationLevel, TransactionScope as _, Transactional as _};
    let mut tx = MemoryDatabase::new()
        .begin(IsolationLevel::Serializable)
        .await
        .expect("begin");
    for refused in [
        tx.savepoint("before").await,
        tx.rollback_to_savepoint("before").await,
        tx.release_savepoint("before").await,
    ] {
        assert_refused_as_a_query(&refused.expect_err("no savepoints"));
    }
}

/// Memory only: it holds models, not columns, inside a transaction as outside one.
#[tokio::test]
async fn an_update_by_filter_is_refused_as_it_is_outside_a_transaction() {
    use fundamental_db::{
        Filter, IsolationLevel, KeyedRepository as _, Repository as _,
        RepositoryTransactionQuery as _, Transaction as _, Transactional as _,
    };
    let (database, notes) = noted();
    let row = notes.insert(&Note::new("kept", 1)).await.expect("insert");
    let query = notes.query().filter(Filter::eq("id", row.id));
    let updates = [("title".to_owned(), "changed".into())];
    let outside = fundamental_db::QueryExecutor::update_where(&notes, &query, &updates)
        .await
        .expect_err("refused outside");
    let mut tx = database
        .begin(IsolationLevel::Serializable)
        .await
        .expect("begin");
    let inside = tx
        .update_where(&query, &updates)
        .await
        .expect_err("refused inside");
    assert_refused_as_a_query(&inside);
    assert_eq!(inside.to_string(), outside.to_string());
    tx.commit().await.expect("commit");
    assert_eq!(notes.find(&row.id).await.expect("find"), Some(row));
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
    use fundamental_db::{IsolationLevel, RepositoryTransaction as _, Transactional as _};
    let account = Account {
        id: Uuid::new_v4(),
        token: Secret::new("sk-test".to_owned()),
    };
    let mut tx = MemoryDatabase::new()
        .begin(IsolationLevel::Serializable)
        .await
        .expect("begin");
    let refused = tx.insert(&account).await.expect_err("no secrets");
    assert!(matches!(refused, DatabaseError::Configuration { .. }));
}

/// Memory only: a commit YugabyteDB would take is refused here, and nothing runs the closure again.
#[tokio::test]
async fn a_closure_whose_commit_is_refused_runs_once() {
    use fundamental_db::{
        IsolationLevel, KeyedRepository as _, Repository as _, RepositoryTransaction as _,
    };
    use fundamental_sql::{Repositories, RepositoriesTransaction as _};
    use std::sync::atomic::{AtomicUsize, Ordering};

    let (database, notes) = noted();
    let mine = Note::new("mine", 1);
    let theirs = Note::new("theirs", 2);
    let runs = AtomicUsize::new(0);
    let refused: DatabaseError =
        Repositories::transaction(&database, IsolationLevel::Serializable, async |tx| {
            runs.fetch_add(1, Ordering::Relaxed);
            tx.rows::<Note>().insert(&mine).await?;
            notes.insert(&theirs).await?;
            Ok(())
        })
        .await
        .expect_err("a conflicting commit");
    assert!(refused.is_retryable());
    assert_eq!(refused.error_code(), "DB_005");
    assert_eq!(runs.load(Ordering::Relaxed), 1);
    assert_eq!(notes.find(&mine.id).await.expect("find"), None);
}

/// Memory only: it refuses a commit over any row of a model written outside the transaction,
/// where YugabyteDB refuses only a conflict with what the transaction read or wrote.
#[tokio::test]
async fn a_commit_is_refused_when_its_rows_were_written_outside_it() {
    use fundamental_db::{
        IsolationLevel, Repository as _, RepositoryTransaction as _, Transaction as _,
        Transactional as _,
    };
    let (database, notes) = noted();
    let mine = Note::new("mine", 1);
    let theirs = Note::new("theirs", 2);
    let mut tx = database
        .begin(IsolationLevel::Serializable)
        .await
        .expect("begin");
    tx.insert(&mine).await.expect("insert");
    notes.insert(&theirs).await.expect("insert outside");
    let refused = tx.commit().await.expect_err("a conflicting commit");
    assert!(matches!(refused, DatabaseError::Transaction { .. }));
    assert_eq!(refused.error_code(), "DB_005");
    assert!(refused.is_retryable());
    use fundamental_db::KeyedRepository as _;
    assert_eq!(notes.find(&mine.id).await.expect("find"), None);
    assert_eq!(notes.find(&theirs.id).await.expect("find"), Some(theirs));
}
