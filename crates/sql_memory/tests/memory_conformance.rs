//! The memory repositories pass the conformance suite YugabyteDB's pass.

mod support;

use fundamental_sql_memory::MemoryDatabase;
use support::{Draft, Entry, Note, Piece, Slugged};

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
async fn a_transaction_is_begun_at_every_isolation_level() {
    support::a_transaction_is_begun_at_every_isolation_level(MemoryDatabase::new()).await;
}

#[tokio::test]
async fn a_transaction_reads_its_own_writes_and_publishes_them_at_its_commit() {
    support::a_transaction_reads_its_own_writes_and_publishes_them_at_its_commit(
        MemoryDatabase::new(),
    )
    .await;
}

#[tokio::test]
async fn a_transaction_rolled_back_leaves_nothing_of_its_writes() {
    support::a_transaction_rolled_back_leaves_nothing_of_its_writes(MemoryDatabase::new()).await;
}

#[tokio::test]
async fn a_transaction_dropped_uncommitted_leaves_nothing_of_its_writes() {
    support::a_transaction_dropped_uncommitted_leaves_nothing_of_its_writes(MemoryDatabase::new())
        .await;
}

#[tokio::test]
async fn a_unique_index_holds_inside_a_transaction() {
    support::a_unique_index_holds_inside_a_transaction(MemoryDatabase::new()).await;
}

#[tokio::test]
async fn a_write_outside_an_open_transaction_is_kept_beside_its_own() {
    support::a_write_outside_an_open_transaction_is_kept_beside_its_own(MemoryDatabase::new())
        .await;
}

#[tokio::test]
async fn a_read_only_transaction_refuses_a_write() {
    support::a_read_only_transaction_refuses_a_write(MemoryDatabase::new()).await;
}

#[tokio::test]
async fn a_second_transaction_waits_for_the_first_and_then_sees_its_rows() {
    use std::time::Duration;

    use fundamental_db::{
        IsolationLevel, KeyedRepositoryTransaction as _, RepositoryTransaction as _,
        Transaction as _, Transactional as _,
    };

    let database = MemoryDatabase::new();
    let mut first = database
        .begin(IsolationLevel::Serializable)
        .await
        .expect("begin");
    let note = Note::new("first", 1);
    first.insert(&note).await.expect("insert");

    let waiting = tokio::spawn({
        let database = database.clone();
        async move { database.begin(IsolationLevel::Serializable).await }
    });
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert!(!waiting.is_finished(), "one transaction at a time");

    first.commit().await.expect("commit");
    let mut second = waiting.await.expect("joined").expect("begin");
    let found: Option<Note> = second.find(&note.id).await.expect("find");
    assert_eq!(found, Some(note));
    second.rollback().await.expect("rollback");
}

#[tokio::test]
async fn a_commit_clashing_with_a_row_written_outside_publishes_nothing() {
    use fundamental_db::{
        IsolationLevel, QueryExecutor as _, Repository as _, RepositoryTransaction as _,
        Transaction as _, Transactional as _,
    };

    let database = MemoryDatabase::new();
    let ours = uuid::Uuid::new_v4();
    let mut tx = database
        .begin(IsolationLevel::Serializable)
        .await
        .expect("begin");
    tx.insert(&Slugged::new(ours, "acme"))
        .await
        .expect("insert");
    tx.insert(&Slugged::new(ours, "shop"))
        .await
        .expect("insert");

    let slugs = database.repository::<Slugged>();
    let theirs = Slugged::new(ours, "acme");
    slugs.insert(&theirs).await.expect("written outside");

    support::refused_by(tx.commit().await, "conformance_slugs_by_slug");
    let held = slugs.execute(&slugs.query()).await.expect("execute");
    assert_eq!(held, [theirs], "none of the transaction's rows");
}

#[tokio::test]
async fn a_savepoint_is_refused_and_not_ignored() {
    use fundamental_core::Error as _;
    use fundamental_db::{
        DatabaseError, IsolationLevel, RepositoryTransaction as _, Transaction as _,
        TransactionScope as _, Transactional as _,
    };

    let database = MemoryDatabase::new();
    let mut tx = database
        .begin(IsolationLevel::Serializable)
        .await
        .expect("begin");
    tx.insert(&Note::new("kept", 1)).await.expect("insert");
    let refused = [
        tx.savepoint("before").await,
        tx.rollback_to_savepoint("before").await,
        tx.release_savepoint("before").await,
    ];
    for refused in refused {
        let error = refused.expect_err("no savepoints in memory");
        assert!(
            matches!(error, DatabaseError::Transaction { .. }),
            "{error:?}"
        );
        assert_eq!(error.error_code(), "DB_005");
    }
    tx.commit().await.expect("commit");
    assert_eq!(support::on_record(&database).await, ["kept"]);
}
