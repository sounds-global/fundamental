//! Fresh test schemas, with or without the job table, and pools that seal outbox rows.

use fundamental_db::migration::{Lints, MigrationConfig, MigrationGuard};
use fundamental_db_migrator::MigrateRunner;
use fundamental_jobs::JOBS_MIGRATIONS;
use fundamental_sql::SqlPool;
use fundamental_test_containers::sql::SqlSchema;
use tempfile::tempdir;

use super::sealing;

/// A fresh schema that has no job table, and a pool that seals outbox rows.
pub async fn schema_without_jobs() -> (SqlSchema, SqlPool) {
    let schema = SqlSchema::mint().await.expect("a test schema");
    let pool = schema.pool().clone().with_key_manager(sealing());
    (schema, pool)
}

/// A fresh schema with the job table applied through the embedded migrations, an effects table,
/// and a pool that seals outbox rows.
pub async fn schema_with_jobs() -> (SqlSchema, SqlPool) {
    let schema = SqlSchema::mint().await.expect("a test schema");
    let dir = tempdir().expect("a temporary directory");
    MigrateRunner::new(
        MigrationConfig {
            migrations_dir: dir.path().to_path_buf(),
            environment: "test".to_owned(),
            is_protected: false,
        },
        MigrationGuard::new(1_000, Lints::default(), &[]),
    )
    .with_embedded(&JOBS_MIGRATIONS)
    .apply_sql(schema.pool())
    .await
    .expect("the job table applies");
    let pool = schema.pool().clone().with_key_manager(sealing());
    pool.execute_ddl(
        "CREATE TABLE IF NOT EXISTS effects \
         (id UUID PRIMARY KEY, kind TEXT NOT NULL, subject TEXT NOT NULL, \
          due_at TIMESTAMPTZ NOT NULL, fired_at TIMESTAMPTZ NOT NULL, sequence BIGINT NOT NULL)",
    )
    .await
    .expect("create effects");
    (schema, pool)
}
