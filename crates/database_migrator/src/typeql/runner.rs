//! [`MigrateRunner`]'s TypeDB commands: `apply`, `check`, `status`, and what `verify` and
//! `resolve` answer for an engine whose migrations commit whole.

use fundamental_core::AnyError;
use fundamental_db::migration::{MigrationError, MigrationResult};
use fundamental_typeql::TypeqlPool;
use fundamental_typeql::migration::{
    MigrationFile, TypeqlMigrationError, TypeqlMigrations, TypeqlMigrator, TypeqlSchema,
};
use tracing::field::Empty;
use tracing::{Span, info, instrument};

use super::{TypeqlCheck, TypeqlCommandError, TypeqlStatus};
use crate::MigrateRunner;

impl MigrateRunner {
    /// Registers the app's TypeDB models: the schema its `migrations/typeql/` files are
    /// generated from, with what it renamed and retired.
    #[must_use]
    pub fn typeql_schema(mut self, schema: TypeqlSchema) -> Self {
        self.typeql = Some(schema);
        self
    }

    /// The registered TypeDB models with this runner's migrations directory: its
    /// `typeql/<name>.up.tql` files and its `schema.tql` snapshot.
    ///
    /// # Errors
    /// [`TypeqlCommandError::NoSchema`] when no models were registered.
    pub fn typeql_migrations(&self) -> MigrationResult<TypeqlMigrations> {
        let schema = self
            .typeql
            .clone()
            .ok_or_else(|| MigrationError::from(AnyError::new(TypeqlCommandError::NoSchema)))?;
        Ok(TypeqlMigrations::new(
            schema,
            self.manager().config().migrations_dir.clone(),
        ))
    }

    /// Applies the TypeDB migration files `pool`'s database has not run, in name order, each
    /// in one schema transaction with its ledger row. Returns the names applied.
    ///
    /// Running it again applies nothing: a file the ledger names is skipped, and one edited
    /// since it was applied is refused before anything runs.
    ///
    /// # Errors
    /// What [`TypeqlMigrations::apply`] refuses, with its `TYPEQL_MIG_…` code kept, and
    /// [`TypeqlCommandError::NoSchema`].
    #[instrument(skip(self, pool), fields(applied = Empty), err(Debug))]
    pub async fn apply_typeql(&self, pool: &TypeqlPool) -> MigrationResult<Vec<String>> {
        let applied = self
            .typeql_migrations()?
            .apply(pool)
            .await
            .map_err(from_typeql)?;
        Span::current().record("applied", applied.len());
        Ok(applied)
    }

    /// The names of the TypeDB migrations `pool`'s database ran, in name order.
    ///
    /// # Errors
    /// The ledger cannot be read.
    pub async fn applied_typeql(&self, pool: &TypeqlPool) -> MigrationResult<Vec<String>> {
        let applied = TypeqlMigrator::new(pool.clone())
            .applied()
            .await
            .map_err(from_typeql)?;
        Ok(applied
            .iter()
            .map(|record| record.name().to_owned())
            .collect())
    }

    /// Checks a TypeDB database against the migration files and the models.
    ///
    /// Three comparisons, the first two exact: the models against the files and their snapshot
    /// ([`TypeqlMigrations::check`], which needs no database), the files against the ledger,
    /// and the schema the database holds against the models
    /// ([`TypeqlMigrations::drift`]), which is reported and never refuses.
    ///
    /// # Errors
    /// - [`TypeqlMigrationError::Pending`], `Refused` or `Stale` when the models declare what
    ///   no file makes: write the file with `fun migrate generate <name>`.
    /// - [`MigrationError::UnappliedMigrations`] when a file has not been applied.
    /// - A file or the database cannot be read, and [`TypeqlCommandError::NoSchema`].
    #[instrument(skip(self, pool), err(Debug))]
    pub async fn check_typeql(&self, pool: &TypeqlPool) -> MigrationResult<TypeqlCheck> {
        let migrations = self.typeql_migrations()?;
        migrations.check().map_err(from_typeql)?;
        let files = migrations.files().map_err(from_typeql)?;
        let applied = self.applied_typeql(pool).await?;
        let check = TypeqlCheck {
            unapplied: unapplied(&files, &applied),
            drift: migrations.drift(pool).await.map_err(from_typeql)?,
        };
        if check.has_unapplied() {
            return Err(MigrationError::UnappliedMigrations {
                message: check.summary(),
                names: check.unapplied,
            });
        }
        info!(
            drift = check.drift.len(),
            "every TypeDB migration is applied"
        );
        Ok(check)
    }

    /// Where every TypeDB migration stands in `pool`'s database: applied, with its checksum
    /// and time, or pending.
    ///
    /// # Errors
    /// A migration file or the ledger cannot be read, and [`TypeqlCommandError::NoSchema`].
    #[instrument(skip(self, pool), err(Debug))]
    pub async fn status_typeql(&self, pool: &TypeqlPool) -> MigrationResult<TypeqlStatus> {
        let files = self.typeql_migrations()?.files().map_err(from_typeql)?;
        let applied = TypeqlMigrator::new(pool.clone())
            .applied()
            .await
            .map_err(from_typeql)?;
        Ok(TypeqlStatus::of(&files, &applied))
    }

    /// What `verify` checks of the TypeDB migrations, and a line saying so: that the models,
    /// the snapshot and the files agree ([`TypeqlMigrations::check`]).
    ///
    /// Nothing is replayed into a scratch database and nothing is compared with the base
    /// revision, as `verify_sql` does for SQL: the line says that too.
    ///
    /// # Errors
    /// What [`TypeqlMigrations::check`] refuses, and [`TypeqlCommandError::NoSchema`].
    #[expect(
        clippy::cognitive_complexity,
        reason = "straight-line; the span's error event expansion is counted"
    )]
    #[instrument(skip(self), err(Debug))]
    pub fn verify_typeql(&self) -> MigrationResult<String> {
        let migrations = self.typeql_migrations()?;
        migrations.check().map_err(from_typeql)?;
        let files = migrations.files().map_err(from_typeql)?.len();
        Ok(format!(
            "the models, the snapshot and the {files} migration file(s) agree; not replayed \
             into a scratch database or compared with the base revision, which `verify` does \
             for SQL alone"
        ))
    }

    /// Answers a `resolve` of `name` for TypeDB: a refusal when it names a TypeDB migration
    /// file, since there is never one to settle, and nothing when it names none, so the caller
    /// reports it not found.
    ///
    /// # Errors
    /// [`TypeqlCommandError::NothingToResolve`] when `name` is a TypeDB migration; a file
    /// cannot be read; and [`TypeqlCommandError::NoSchema`].
    #[expect(
        clippy::cognitive_complexity,
        reason = "straight-line; the span's error event expansion is counted"
    )]
    #[instrument(skip(self), err(Debug))]
    pub fn resolve_typeql(&self, name: &str) -> MigrationResult<()> {
        let files = self.typeql_migrations()?.files().map_err(from_typeql)?;
        if files.iter().any(|file| file.name() == name) {
            return Err(AnyError::new(TypeqlCommandError::NothingToResolve {
                name: name.to_owned(),
            })
            .into());
        }
        Ok(())
    }
}

/// The files, by name, the ledger does not hold, in order.
fn unapplied(files: &[MigrationFile], applied: &[String]) -> Vec<String> {
    files
        .iter()
        .map(MigrationFile::name)
        .filter(|name| !applied.iter().any(|ran| ran == name))
        .map(str::to_owned)
        .collect()
}

/// A TypeDB migration refusal as a migration error, with its code, its messages and its
/// cause kept.
fn from_typeql(error: TypeqlMigrationError) -> MigrationError {
    AnyError::new(error).into()
}

#[cfg(test)]
mod tests {
    use fundamental_core::Error as _;
    use fundamental_core::model::typeql::{AttributeType, ValueType};
    use fundamental_db::migration::{MigrationConfig, MigrationGuard};
    use fundamental_typeql::migration::{MigrationFile, TypeqlSchema};
    use tempfile::TempDir;

    use super::unapplied;
    use crate::MigrateRunner;

    const NICK: AttributeType = AttributeType {
        label: "nick",
        sub: None,
        is_abstract: false,
        value: ValueType::String,
        constraints: &[],
        independent: false,
    };

    fn runner(dir: &TempDir) -> MigrateRunner {
        MigrateRunner::new(
            MigrationConfig {
                migrations_dir: dir.path().to_path_buf(),
                environment: "test".to_owned(),
                is_protected: false,
            },
            MigrationGuard::unenforced(),
        )
    }

    fn nicknamed(dir: &TempDir) -> MigrateRunner {
        runner(dir).typeql_schema(TypeqlSchema::new().attribute_type(NICK))
    }

    #[test]
    fn a_runner_given_no_typedb_models_refuses_by_name() {
        let dir = TempDir::new().expect("a directory");
        let refused = runner(&dir).typeql_migrations().expect_err("no models");
        assert_eq!(refused.error_code(), "MIGRATE_TYPEQL_001");
    }

    #[test]
    fn the_files_the_ledger_does_not_name_are_unapplied_in_order() {
        let file = |name: &str| {
            MigrationFile::new(name, "define attribute nick, value string;").expect("a migration")
        };
        let files = [file("0001_init"), file("0002_nick"), file("0003_age")];
        assert_eq!(
            unapplied(&files, &["0001_init".to_owned()]),
            ["0002_nick", "0003_age"]
        );
        assert!(unapplied(&files[..1], &["0001_init".to_owned()]).is_empty());
    }

    #[test]
    fn a_resolve_naming_a_typedb_migration_is_refused_and_any_other_name_is_left() {
        let dir = TempDir::new().expect("a directory");
        let runner = nicknamed(&dir);
        runner
            .typeql_migrations()
            .expect("models")
            .generate("init")
            .expect("generated");

        let refused = runner.resolve_typeql("0001_init").expect_err("refused");
        assert_eq!(refused.error_code(), "MIGRATE_TYPEQL_002");
        assert_eq!(refused.http_status_code(), 409);
        assert!(refused.to_string().contains("0001_init"), "{refused}");
        runner
            .resolve_typeql("0007_index_orders")
            .expect("not a TypeDB migration: left to the caller");
    }

    #[test]
    fn verify_passes_while_the_models_are_their_files_and_says_what_it_did_not_do() {
        let dir = TempDir::new().expect("a directory");
        let runner = nicknamed(&dir);
        runner
            .typeql_migrations()
            .expect("models")
            .generate("init")
            .expect("generated");

        let said = runner.verify_typeql().expect("verified");
        assert!(said.contains("1 migration file(s) agree"), "{said}");
        assert!(said.contains("not replayed"), "{said}");
    }

    #[test]
    fn verify_refuses_models_no_file_makes_with_the_generators_code_and_statements() {
        let dir = TempDir::new().expect("a directory");
        let refused = nicknamed(&dir).verify_typeql().expect_err("pending");
        assert_eq!(refused.error_code(), "TYPEQL_MIG_005");
        assert_eq!(refused.http_status_code(), 409);
        let detail = refused.developer_message().expect("the statements");
        assert!(detail.contains("define attribute nick"), "{detail}");
    }
}
