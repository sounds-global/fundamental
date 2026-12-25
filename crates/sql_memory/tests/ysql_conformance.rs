//! YugabyteDB's repositories pass the conformance suite; requires Docker.

mod support;

use fundamental_core::Error as _;
use fundamental_core::model::{SqlDb, SqlModel};
use fundamental_db::migration::{ModelSchema, render};
use fundamental_db::{DatabaseError, IsolationLevel, Savepoints as _, Transactional as _};
use fundamental_sql::{FromRow, SqlPool, SqlRepository, ToRow};
use fundamental_test_containers::sql::SqlSchema;
use support::{Draft, Entry, Note, Piece, Slugged, transactions};

/// A schema holding the notes, its pool to open transactions on, and their repository.
async fn noted() -> (SqlSchema, SqlPool, SqlRepository<Note>) {
    let (schema, notes) = on_ysql::<Note>().await;
    let pool = schema.pool().clone();
    (schema, pool, notes)
}

/// A YugabyteDB refusal reaches the caller as the adapter's own error, erased.
#[track_caller]
fn refused_as(refused: &DatabaseError, code: &str, status: u16) {
    assert!(matches!(refused, DatabaseError::Other(_)), "{refused:?}");
    assert_eq!(refused.error_code(), code, "{refused:?}");
    assert_eq!(refused.http_status_code(), status, "{refused:?}");
}

/// A schema holding `M`'s tables as the generated migrations make them, and `M`'s repository on it.
async fn on_ysql<M>() -> (SqlSchema, SqlRepository<M>)
where
    M: ModelSchema<SqlDb> + SqlModel + FromRow + ToRow + Send + Sync,
{
    let schema = SqlSchema::mint().await.expect("a test schema");
    let own = M::table_schema();
    let companion = M::translation_schema();
    for statement in render::create_all(&own)
        .into_iter()
        .chain(companion.iter().flat_map(render::create_all))
    {
        schema
            .pool()
            .execute_ddl(&statement)
            .await
            .expect("the table exists");
    }
    let repository = schema.pool().repository::<M>();
    (schema, repository)
}

#[tokio::test]
async fn a_row_inserted_is_found_by_its_id() {
    let (_schema, notes) = on_ysql::<Note>().await;
    support::a_row_inserted_is_found_by_its_id(notes).await;
}

#[tokio::test]
async fn a_second_row_of_one_key_is_refused_as_its_primary_key() {
    let (_schema, notes) = on_ysql::<Note>().await;
    support::a_second_row_of_one_key_is_refused_as_its_primary_key(notes).await;
}

#[tokio::test]
async fn an_update_replaces_the_row_its_key_names() {
    let (_schema, notes) = on_ysql::<Note>().await;
    support::an_update_replaces_the_row_its_key_names(notes).await;
}

#[tokio::test]
async fn an_upsert_writes_a_row_or_replaces_the_one_its_key_names() {
    let (_schema, notes) = on_ysql::<Note>().await;
    support::an_upsert_writes_a_row_or_replaces_the_one_its_key_names(notes).await;
}

#[tokio::test]
async fn a_row_deleted_is_gone_and_said_once() {
    let (_schema, notes) = on_ysql::<Note>().await;
    support::a_row_deleted_is_gone_and_said_once(notes).await;
}

#[tokio::test]
async fn a_query_keeps_the_rows_a_comparison_matches() {
    let (_schema, notes) = on_ysql::<Note>().await;
    support::a_query_keeps_the_rows_a_comparison_matches(notes).await;
}

#[tokio::test]
async fn a_query_keeps_the_rows_a_set_a_null_or_a_pattern_matches() {
    let (_schema, notes) = on_ysql::<Note>().await;
    support::a_query_keeps_the_rows_a_set_a_null_or_a_pattern_matches(notes).await;
}

#[tokio::test]
async fn a_query_keeps_the_rows_a_combination_matches() {
    let (_schema, notes) = on_ysql::<Note>().await;
    support::a_query_keeps_the_rows_a_combination_matches(notes).await;
}

#[tokio::test]
async fn a_query_reads_its_rows_in_order_a_page_at_a_time() {
    let (_schema, notes) = on_ysql::<Note>().await;
    support::a_query_reads_its_rows_in_order_a_page_at_a_time(notes).await;
}

#[tokio::test]
async fn a_null_sorts_last_going_up_and_first_going_down() {
    let (_schema, notes) = on_ysql::<Note>().await;
    support::a_null_sorts_last_going_up_and_first_going_down(notes).await;
}

#[tokio::test]
async fn a_count_counts_every_row_its_filters_keep() {
    let (_schema, notes) = on_ysql::<Note>().await;
    support::a_count_counts_every_row_its_filters_keep(notes).await;
}

#[tokio::test]
async fn a_row_deleted_softly_is_read_only_when_asked_for() {
    let (_schema, drafts) = on_ysql::<Draft>().await;
    support::a_row_deleted_softly_is_read_only_when_asked_for(drafts).await;
}

#[tokio::test]
async fn a_row_deleted_softly_is_restored_or_purged() {
    let (_schema, drafts) = on_ysql::<Draft>().await;
    support::a_row_deleted_softly_is_restored_or_purged(drafts).await;
}

#[tokio::test]
async fn a_delete_by_filter_removes_the_rows_it_keeps() {
    let (_schema, notes) = on_ysql::<Note>().await;
    support::a_delete_by_filter_removes_the_rows_it_keeps(notes).await;
}

#[tokio::test]
async fn a_row_is_one_organisations_by_its_leading_key() {
    let (_schema, entries) = on_ysql::<Entry>().await;
    support::a_row_is_one_organisations_by_its_leading_key(entries).await;
}

#[tokio::test]
async fn a_read_across_leading_keys_sees_every_organisations_rows() {
    let (_schema, entries) = on_ysql::<Entry>().await;
    support::a_read_across_leading_keys_sees_every_organisations_rows(entries).await;
}

#[tokio::test]
async fn a_row_reads_back_with_every_value_it_was_written_with() {
    let (_schema, pieces) = on_ysql::<Piece>().await;
    support::a_row_reads_back_with_every_value_it_was_written_with(pieces).await;
}

#[tokio::test]
async fn a_column_the_table_lacks_is_refused() {
    let (_schema, notes) = on_ysql::<Note>().await;
    support::a_column_the_table_lacks_is_refused(notes).await;
}

#[tokio::test]
async fn a_database_hands_out_each_models_repository() {
    let (schema, _) = on_ysql::<Note>().await;
    let entries = <Entry as ModelSchema<SqlDb>>::table_schema();
    for statement in render::create_all(&entries) {
        schema
            .pool()
            .execute_ddl(&statement)
            .await
            .expect("the table exists");
    }
    support::a_database_hands_out_each_models_repository(schema.pool().clone()).await;
}

#[tokio::test]
async fn a_transaction_writes_two_models_or_neither() {
    let (schema, _) = on_ysql::<Note>().await;
    let entries = <Entry as ModelSchema<SqlDb>>::table_schema();
    for statement in render::create_all(&entries) {
        schema
            .pool()
            .execute_ddl(&statement)
            .await
            .expect("the table exists");
    }
    support::a_transaction_writes_two_models_or_neither(schema.pool().clone()).await;
}

#[tokio::test]
async fn a_unique_index_refuses_a_second_row_of_its_columns() {
    let (_schema, slugs) = on_ysql::<Slugged>().await;
    support::a_unique_index_refuses_a_second_row_of_its_columns(slugs).await;
}

#[tokio::test]
async fn a_unique_index_holds_the_rows_its_condition_keeps_and_no_null() {
    let (_schema, slugs) = on_ysql::<Slugged>().await;
    support::a_unique_index_holds_the_rows_its_condition_keeps_and_no_null(slugs).await;
}

#[tokio::test]
async fn a_filter_its_column_cannot_take_is_refused() {
    let (_schema, notes) = on_ysql::<Note>().await;
    support::a_filter_its_column_cannot_take_is_refused(notes).await;
}

#[tokio::test]
async fn a_flag_a_day_and_a_moment_take_only_their_own_values() {
    let (_schema, pieces) = on_ysql::<Piece>().await;
    support::a_flag_a_day_and_a_moment_take_only_their_own_values(pieces).await;
}

#[tokio::test]
async fn a_moment_reads_back_to_the_microsecond_it_is_kept_at() {
    let (_schema, pieces) = on_ysql::<Piece>().await;
    support::a_moment_reads_back_to_the_microsecond_it_is_kept_at(pieces).await;
}

#[tokio::test]
async fn a_transaction_queries_committed_rows_and_its_own_writes() {
    let (schema, notes) = on_ysql::<Note>().await;
    support::a_transaction_queries_committed_rows_and_its_own_writes(schema.pool().clone(), notes)
        .await;
}

#[tokio::test]
async fn a_transaction_deletes_by_filter_for_itself_until_it_commits() {
    let (schema, notes) = on_ysql::<Note>().await;
    support::a_transaction_deletes_by_filter_for_itself_until_it_commits(
        schema.pool().clone(),
        notes,
    )
    .await;
}

#[tokio::test]
async fn a_transaction_soft_deletes_restores_and_purges() {
    let (schema, drafts) = on_ysql::<Draft>().await;
    support::a_transaction_soft_deletes_restores_and_purges(schema.pool().clone(), drafts).await;
}

#[tokio::test]
async fn a_transaction_refuses_to_soft_delete_a_model_that_is_not_soft_deleted() {
    let (schema, notes) = on_ysql::<Note>().await;
    let refused = support::a_transaction_refuses_to_soft_delete_a_model_that_is_not_soft_deleted(
        schema.pool().clone(),
        notes,
    )
    .await;
    // YugabyteDB refuses the column the table does not have.
    for refused in refused {
        assert!(matches!(refused, DatabaseError::Other(_)), "{refused:?}");
        assert_eq!(refused.error_code(), "SQL_001");
        assert_eq!(refused.http_status_code(), 500);
    }
}

#[tokio::test]
async fn a_checked_translation_reads_back_as_written() {
    let (_schema, pieces) = on_ysql::<Piece>().await;
    support::a_checked_translation_reads_back_as_written(pieces).await;
}

#[tokio::test]
async fn a_committed_write_is_seen_outside() {
    let (_schema, pool, notes) = noted().await;
    transactions::a_committed_write_is_seen_outside(pool, notes).await;
}

#[tokio::test]
async fn a_rolled_back_write_leaves_no_row() {
    let (_schema, pool, notes) = noted().await;
    transactions::a_rolled_back_write_leaves_no_row(pool, notes).await;
}

#[tokio::test]
async fn a_transaction_dropped_uncommitted_leaves_no_row() {
    let (_schema, pool, notes) = noted().await;
    transactions::a_transaction_dropped_uncommitted_leaves_no_row(pool, notes).await;
}

#[tokio::test]
async fn a_transaction_reads_its_own_writes_and_no_one_else_does_until_it_commits() {
    let (_schema, pool, notes) = noted().await;
    transactions::a_transaction_reads_its_own_writes_and_no_one_else_does_until_it_commits(
        pool, notes,
    )
    .await;
}

#[tokio::test]
async fn an_update_an_upsert_and_a_delete_commit_together() {
    let (_schema, pool, notes) = noted().await;
    transactions::an_update_an_upsert_and_a_delete_commit_together(pool, notes).await;
}

#[tokio::test]
async fn a_second_row_of_one_key_is_refused_inside_a_transaction() {
    let (_schema, pool, _) = noted().await;
    let refused = transactions::a_second_row_of_one_key_is_refused_inside_a_transaction(pool).await;
    refused_as(&refused, "SQL_005", 400);
}

#[tokio::test]
async fn an_insert_if_absent_leaves_a_held_key_untouched() {
    let (_schema, pool, notes) = noted().await;
    transactions::an_insert_if_absent_leaves_a_held_key_untouched(pool, notes).await;
}

#[tokio::test]
async fn a_read_only_transaction_refuses_a_write() {
    let (_schema, pool, _) = noted().await;
    let refused = transactions::a_read_only_transaction_refuses_a_write(pool).await;
    refused_as(&refused, "SQL_001", 500);
}

/// YugabyteDB only: the memory database keeps no savepoints, so it has no such method to call.
#[tokio::test]
async fn a_savepoint_never_opened_is_refused() {
    let (_schema, pool, _) = noted().await;
    let mut tx = pool
        .begin(IsolationLevel::Serializable)
        .await
        .expect("begin");
    let refused = tx
        .rollback_to_savepoint("never_opened")
        .await
        .expect_err("no such savepoint");
    refused_as(&refused, "SQL_001", 500);
}
