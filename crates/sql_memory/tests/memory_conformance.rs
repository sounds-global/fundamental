//! The memory repositories pass the conformance suite YugabyteDB's pass.

mod support;

use fundamental_core::Error as _;
use fundamental_db::DatabaseError;
use fundamental_sql_memory::{MemoryDatabase, MemoryRepository};
use support::{Draft, Entry, Note, Piece, Slugged, transactions};

/// An empty database, and its notes to read outside a transaction.
fn noted() -> (MemoryDatabase, MemoryRepository<Note>) {
    let database = MemoryDatabase::new();
    let notes = database.repository();
    (database, notes)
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
    id: uuid::Uuid,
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
        id: uuid::Uuid::new_v4(),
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
    assert!(matches!(refused, DatabaseError::Query { .. }));
    assert_eq!(refused.error_code(), "DB_002");
    assert_eq!(refused.http_status_code(), 500);
}

#[tokio::test]
async fn a_savepoint_never_opened_is_refused() {
    let refused = transactions::a_savepoint_never_opened_is_refused(MemoryDatabase::new()).await;
    assert!(matches!(refused, DatabaseError::Query { .. }));
    assert_eq!(refused.error_code(), "DB_002");
    assert_eq!(refused.http_status_code(), 500);
}

/// Memory only: YugabyteDB keeps savepoints, the memory database refuses to open one.
#[tokio::test]
async fn a_savepoint_is_not_opened() {
    use fundamental_db::{IsolationLevel, TransactionScope as _, Transactional as _};
    let mut tx = MemoryDatabase::new()
        .begin(IsolationLevel::Serializable)
        .await
        .expect("begin");
    let refused = tx.savepoint("before").await.expect_err("no savepoints");
    assert!(matches!(refused, DatabaseError::Query { .. }));
    assert_eq!(refused.error_code(), "DB_002");
    assert_eq!(refused.http_status_code(), 500);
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
