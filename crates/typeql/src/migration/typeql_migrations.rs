//! [`TypeqlMigrations`]: a crate's models and the migration files generated from them.

use std::borrow::Cow;
use std::path::{Path, PathBuf};

use fundamental_core::Error;
use fundamental_db::migration::SafetyTier;
use tracing::{info, instrument};

use super::migration_file::is_safe_name;
use super::snapshot_file::SnapshotFile;
use super::{
    MigrationFile, MigrationStep, TypeqlMigrationError, TypeqlMigrator, TypeqlSchema, live_schema,
};
use crate::TypeqlPool;

/// The variable `fun migrate generate <name>` sets for a crate's migration test: the name of
/// the migration to write, or `baseline`. The same one SQL migrations read.
pub(crate) const NAME_VARIABLE: &str = "FUNDAMENTAL_MIGRATION";

/// The variable `fun migrate regenerate` and `fun migrate rebase` set for the same test. Neither
/// rewrites a TypeDB file: see [`unsupported_mode`].
const MODE_VARIABLE: &str = "FUNDAMENTAL_MIGRATION_MODE";

/// The directory, under the migrations directory, that holds the TypeQL files.
const FILES: &str = "typeql";

/// The snapshot's file name, in the migrations directory.
const SNAPSHOT: &str = "schema.tql";

/// What every migration file's name ends with.
const EXTENSION: &str = ".up.tql";

/// One crate's TypeDB models and its `migrations` directory: the model is the schema, and
/// the files are generated from it.
///
/// ```text
/// migrations/
///   schema.tql                 the schema after the last file, and that file's checksum
///   typeql/
///     0001_init.up.tql         forward-only, one schema query per statement
///     0002_nickname.up.tql
/// ```
///
/// The workflow is the one SQL migrations have. The crate holds one test:
///
/// ```no_run
/// use fundamental_typeql::migration::{TypeqlMigrations, TypeqlSchema};
///
/// fn migrations() -> TypeqlMigrations {
///     let schema = TypeqlSchema::new(); // .entity::<Person>().relation::<Employment>()…
///     TypeqlMigrations::new(schema, concat!(env!("CARGO_MANIFEST_DIR"), "/migrations"))
/// }
///
/// // In `tests/migrations.rs`, so `fun migrate generate` finds it:
/// // #[test]
/// fn the_models_are_their_migrations() {
///     migrations().the_models_are_their_migrations();
/// }
/// ```
///
/// - After changing a model, `fun migrate generate <name>` runs that test with the name set,
///   which calls [`generate`](Self::generate): the next file and the new snapshot appear.
/// - In CI the test runs with nothing set and calls [`check`](Self::check): it fails while
///   the models declare what no file makes.
/// - When the application starts, or in its migrate binary, [`apply`](Self::apply) runs the
///   files the database has not run.
///
/// Generating needs no database: the models are diffed against the snapshot.
#[derive(Debug, Clone)]
#[must_use]
pub struct TypeqlMigrations {
    schema: TypeqlSchema,
    dir: PathBuf,
}

impl TypeqlMigrations {
    /// The migrations of `schema`, kept in the directory `dir` (a crate's `migrations`).
    pub fn new(schema: TypeqlSchema, dir: impl Into<PathBuf>) -> Self {
        Self {
            schema,
            dir: dir.into(),
        }
    }

    /// The models the files are generated from.
    pub const fn schema(&self) -> &TypeqlSchema {
        &self.schema
    }

    /// The migration files in the directory, in name order. None when there is no directory.
    ///
    /// # Errors
    /// [`TypeqlMigrationError::Io`] when the directory or a file cannot be read, and what
    /// [`MigrationFile::new`] refuses.
    pub fn files(&self) -> Result<Vec<MigrationFile>, TypeqlMigrationError> {
        let dir = self.dir.join(FILES);
        let entries = match std::fs::read_dir(&dir) {
            Ok(entries) => entries,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(source) => return Err(io(&dir, source)),
        };
        let mut names = Vec::new();
        for entry in entries {
            let entry = entry.map_err(|source| io(&dir, source))?;
            let file_name = entry.file_name();
            if let Some(name) = file_name.to_str().and_then(|n| n.strip_suffix(EXTENSION)) {
                names.push(name.to_owned());
            }
        }
        names.sort();
        names
            .into_iter()
            .map(|name| {
                let path = dir.join(format!("{name}{EXTENSION}"));
                let text = std::fs::read_to_string(&path).map_err(|source| io(&path, source))?;
                MigrationFile::new(name, text)
            })
            .collect()
    }

    /// The steps the next migration would hold: what turns the snapshot into the models.
    /// Empty when the models are their migrations.
    ///
    /// # Errors
    /// What [`check`](Self::check) refuses, apart from the pending steps themselves.
    pub fn pending(&self) -> Result<Vec<MigrationStep>, TypeqlMigrationError> {
        let (snapshot, _) = self.committed()?;
        self.schema.steps_from(&snapshot.model)
    }

    /// Checks that the models and the migration files agree: nothing is pending.
    ///
    /// # Errors
    /// - [`TypeqlMigrationError::Pending`]: the models declare what no file makes; the error
    ///   lists the statements the next migration would hold.
    /// - [`TypeqlMigrationError::Refused`]: the models drop something without retiring it.
    /// - [`TypeqlMigrationError::Resealed`]: a stored field became encrypted, or stopped
    ///   being encrypted, under the label it had.
    /// - [`TypeqlMigrationError::Stale`]: the snapshot is not the schema after the last
    ///   file (a file was added or edited by hand, or a merge brought another's in).
    /// - What [`TypeqlSchema::model`] and [`files`](Self::files) refuse.
    pub fn check(&self) -> Result<(), TypeqlMigrationError> {
        let pending = self.pending()?;
        if pending.is_empty() {
            return Ok(());
        }
        Err(TypeqlMigrationError::Pending {
            report: report(&pending),
        })
    }

    /// Writes the next migration file, named `<number>_<name>.up.tql`, and the snapshot
    /// after it. Answers the file written, or `None` when the models are their migrations
    /// and there is nothing to write.
    ///
    /// # Errors
    /// [`TypeqlMigrationError::UnsafeName`] for a name that is no file name, what
    /// [`check`](Self::check) refuses apart from the pending steps, and
    /// [`TypeqlMigrationError::Io`] when a file cannot be written.
    #[instrument(level = "info", skip(self), fields(dir = %self.dir.display()))]
    pub fn generate(&self, name: &str) -> Result<Option<PathBuf>, TypeqlMigrationError> {
        if !is_safe_name(name) {
            return Err(TypeqlMigrationError::UnsafeName {
                name: name.to_owned(),
            });
        }
        let (snapshot, files) = self.committed()?;
        let steps = self.schema.steps_from(&snapshot.model)?;
        if steps.is_empty() {
            return Ok(None);
        }
        let file = MigrationFile::new(
            format!("{:04}_{name}", files.len() + 1),
            MigrationFile::generated_text(&steps),
        )?;
        self.write_file(&file).map(Some)
    }

    /// Writes `file` into the directory, then the snapshot after it.
    fn write_file(&self, file: &MigrationFile) -> Result<PathBuf, TypeqlMigrationError> {
        let dir = self.dir.join(FILES);
        std::fs::create_dir_all(&dir).map_err(|source| io(&dir, source))?;
        let path = dir.join(format!("{}{EXTENSION}", file.name()));
        std::fs::write(&path, file.text()).map_err(|source| io(&path, source))?;
        self.write_snapshot(Some(file.checksum().to_owned()))?;
        info!(file = %path.display(), statements = file.statements().len(), "migration written");
        Ok(path)
    }

    /// Writes the snapshot from the models as they are, on top of the files as they are, and
    /// answers its path: the first snapshot of a schema whose files were written by hand.
    ///
    /// # Errors
    /// What [`TypeqlSchema::model`] and [`files`](Self::files) refuse, and
    /// [`TypeqlMigrationError::Io`] when the snapshot cannot be written.
    pub fn write_baseline(&self) -> Result<PathBuf, TypeqlMigrationError> {
        let last = self.files()?.last().map(|file| file.checksum().to_owned());
        self.write_snapshot(last)
    }

    /// Applies the files `pool`'s database has not run, in order, and answers the names of
    /// those this call applied. See [`TypeqlMigrator::apply_all`].
    ///
    /// # Errors
    /// What [`files`](Self::files) and [`TypeqlMigrator::apply_all`] refuse.
    pub async fn apply(&self, pool: &TypeqlPool) -> Result<Vec<String>, TypeqlMigrationError> {
        let files = self.files()?;
        TypeqlMigrator::new(pool.clone()).apply_all(&files).await
    }

    /// The steps that would turn the schema `pool`'s database holds into the models: empty
    /// when the database is what the models declare.
    ///
    /// An attribute type that holds an encrypted field's ciphertext without the marker of
    /// one, or the reverse, is among them, as the step that gives or takes the marker.
    ///
    /// # Errors
    /// What [`live_schema`] and [`TypeqlSchema::drift_from`] refuse.
    pub async fn drift(
        &self,
        pool: &TypeqlPool,
    ) -> Result<Vec<MigrationStep>, TypeqlMigrationError> {
        self.schema.drift_from(&live_schema(pool).await?)
    }

    /// A crate's migration test: [`check`](Self::check)s that its models are its migrations,
    /// or, when `fun migrate generate <name>` set `FUNDAMENTAL_MIGRATION`, writes the next
    /// file ([`generate`](Self::generate)) or, for the name `baseline`, the snapshot
    /// ([`write_baseline`](Self::write_baseline)).
    ///
    /// `fun migrate regenerate` and `fun migrate rebase` run this test too, and rewrite SQL
    /// files only: under either it prints that no TypeDB file was rewritten, then checks.
    ///
    /// # Panics
    /// With what disagrees, or what could not be written, so the test fails saying it.
    pub fn the_models_are_their_migrations(&self) {
        if let Some(notice) = unsupported_mode(std::env::var(MODE_VARIABLE).ok().as_deref()) {
            println!("{notice}");
        }
        let name = std::env::var(NAME_VARIABLE).ok();
        let outcome = match name.as_deref().map(str::trim) {
            None | Some("") => self.check().map(|()| None),
            Some("baseline") => self.write_baseline().map(Some),
            Some(name) => self.generate(name),
        };
        match outcome {
            Ok(Some(written)) => println!("typeql: wrote {}", written.display()),
            Ok(None) => {}
            Err(error) => {
                let said = Error::developer_message(&error)
                    .map_or_else(|| error.to_string(), Cow::into_owned);
                panic!("{said}");
            }
        }
    }

    /// The snapshot and the files, once they are known to agree.
    fn committed(&self) -> Result<(SnapshotFile, Vec<MigrationFile>), TypeqlMigrationError> {
        let files = self.files()?;
        let path = self.dir.join(SNAPSHOT);
        let snapshot = match std::fs::read_to_string(&path) {
            Ok(text) => SnapshotFile::read(&text)?,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound && files.is_empty() => {
                SnapshotFile::default()
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Err(stale(
                    "there are migration files and no snapshot; when the files make the \
                     models' schema, write it with `fun migrate generate baseline`",
                ));
            }
            Err(source) => return Err(io(&path, source)),
        };
        if snapshot.parent.as_deref() != files.last().map(MigrationFile::checksum) {
            return Err(stale(
                "its parent is not the last migration file's checksum; a file was added or \
                 edited after it was written",
            ));
        }
        if shares_a_number(&files) {
            return Err(stale("two migration files share a number"));
        }
        Ok((snapshot, files))
    }

    fn write_snapshot(&self, parent: Option<String>) -> Result<PathBuf, TypeqlMigrationError> {
        let snapshot = SnapshotFile {
            parent,
            model: self.schema.model()?,
        };
        std::fs::create_dir_all(&self.dir).map_err(|source| io(&self.dir, source))?;
        let path = self.dir.join(SNAPSHOT);
        std::fs::write(&path, snapshot.written()).map_err(|source| io(&path, source))?;
        Ok(path)
    }
}

/// What a run under `fun migrate regenerate` or `fun migrate rebase` is told: that the command
/// rewrites no TypeDB file, and what was done in its place. `None` for a plain run.
fn unsupported_mode(mode: Option<&str>) -> Option<String> {
    let mode = mode.map(str::trim).filter(|mode| !mode.is_empty())?;
    Some(format!(
        "typeql: `fun migrate {mode}` rewrites SQL migrations only, so no TypeDB file was \
         rewritten; the TypeDB models were checked against their files as they are. A TypeDB \
         change goes in a new file: `fun migrate generate <name>`"
    ))
}

fn io(path: &Path, source: std::io::Error) -> TypeqlMigrationError {
    TypeqlMigrationError::Io {
        path: path.display().to_string(),
        source,
    }
}

fn stale(reason: &str) -> TypeqlMigrationError {
    TypeqlMigrationError::Stale {
        reason: reason.to_owned(),
    }
}

/// The statements of `steps`, one per line, each with its safety tier when it is not safe.
fn report(steps: &[MigrationStep]) -> String {
    steps
        .iter()
        .map(|step| match step.safety() {
            SafetyTier::Safe => step.statement().to_owned(),
            tier => format!("{}  # {tier}", step.statement()),
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Whether two files start with the same number, as two branches that each wrote a
/// migration leave them.
fn shares_a_number(files: &[MigrationFile]) -> bool {
    let numbers: Vec<&str> = files
        .iter()
        .filter_map(|file| file.name().split_once('_').map(|(number, _)| number))
        .collect();
    numbers.windows(2).any(|pair| pair[0] == pair[1])
}

#[cfg(test)]
mod tests {
    use fundamental_core::model::typeql::{
        AttributeType, Cardinality, EntityType, Owns, ValueType,
    };
    use tempfile::TempDir;

    use super::*;

    const NAME: AttributeType = AttributeType {
        label: "name",
        sub: None,
        is_abstract: false,
        value: ValueType::String,
        constraints: &[],
        independent: false,
    };

    const NICK: AttributeType = AttributeType {
        label: "nick",
        ..NAME
    };

    const OWNS_NAME: Owns = Owns {
        attribute: "name",
        cardinality: Cardinality::ONE,
        key: true,
        unique: true,
        constraints: &[],
    };

    const OWNS_NICK: Owns = Owns {
        attribute: "nick",
        cardinality: Cardinality::OPTIONAL,
        key: false,
        unique: false,
        constraints: &[],
    };

    const PERSON: EntityType = EntityType {
        label: "person",
        sub: None,
        is_abstract: false,
        owns: &[OWNS_NAME],
        plays: &[],
    };

    const NICKNAMED: EntityType = EntityType {
        owns: &[OWNS_NAME, OWNS_NICK],
        ..PERSON
    };

    fn first() -> TypeqlSchema {
        TypeqlSchema::new().attribute_type(NAME).entity_type(PERSON)
    }

    fn second() -> TypeqlSchema {
        TypeqlSchema::new()
            .attribute_type(NAME)
            .attribute_type(NICK)
            .entity_type(NICKNAMED)
    }

    fn read(dir: &TempDir, file: &str) -> String {
        std::fs::read_to_string(dir.path().join(file)).expect("the file was written")
    }

    #[test]
    fn the_first_migration_and_its_snapshot_are_written_from_the_models() {
        let dir = TempDir::new().expect("a directory");
        let migrations = TypeqlMigrations::new(first(), dir.path());

        let written = migrations.generate("init").expect("generated");

        assert_eq!(written, Some(dir.path().join("typeql/0001_init.up.tql")));
        assert_eq!(
            read(&dir, "typeql/0001_init.up.tql"),
            "# Generated from the models by `fun migrate generate`.\n\n\
             define attribute name, value string;\n\n\
             define entity person;\n\n\
             define person owns name @key;\n"
        );
        let checksum = migrations.files().expect("files")[0].checksum().to_owned();
        assert_eq!(
            read(&dir, "schema.tql"),
            format!(
                "# The TypeDB schema after the last migration. Written by `fun migrate \
                 generate`; do not edit.\n# parent: {checksum}\n\ndefine\n  attribute name, \
                 value string;\n  entity person, owns name @key;\n"
            )
        );
        migrations.check().expect("the models are their migrations");
        assert_eq!(
            migrations.generate("again").expect("nothing to write"),
            None
        );
    }

    #[test]
    fn a_changed_model_is_pending_until_its_migration_is_generated() {
        let dir = TempDir::new().expect("a directory");
        TypeqlMigrations::new(first(), dir.path())
            .generate("init")
            .expect("generated");
        let changed = TypeqlMigrations::new(second(), dir.path());

        let pending = changed.check().expect_err("pending");
        assert!(
            matches!(&pending, TypeqlMigrationError::Pending { report } if report ==
                "define attribute nick, value string;\ndefine person owns nick @card(0..1);"),
            "{pending:?}"
        );
        assert_eq!(Error::error_code(&pending), "TYPEQL_MIG_005");

        let written = changed.generate("nickname").expect("generated");
        assert_eq!(
            written,
            Some(dir.path().join("typeql/0002_nickname.up.tql"))
        );
        changed.check().expect("in sync");
        let names: Vec<String> = changed
            .files()
            .expect("files")
            .iter()
            .map(|file| file.name().to_owned())
            .collect();
        assert_eq!(names, ["0001_init", "0002_nickname"]);
    }

    #[test]
    fn a_dropped_model_is_refused_and_nothing_is_written() {
        let dir = TempDir::new().expect("a directory");
        TypeqlMigrations::new(second(), dir.path())
            .generate("init")
            .expect("generated");
        let dropped = TypeqlMigrations::new(first(), dir.path());

        let refused = dropped.generate("drop").expect_err("refused");

        assert!(
            matches!(&refused, TypeqlMigrationError::Refused { report }
                if report.contains("nick: the type is gone") && report.contains("person: `owns nick` is gone")),
            "{refused:?}"
        );
        assert_eq!(dropped.files().expect("files").len(), 1);

        let retired = first().retired("nick").retired_owns("person", "nick");
        let written = TypeqlMigrations::new(retired, dir.path())
            .generate("drop")
            .expect("generated");
        assert!(written.is_some());
        assert!(read(&dir, "typeql/0002_drop.up.tql").ends_with(
            "# destructive: refused while instances exist; delete them first.\n\
                 undefine owns nick from person;\n\n\
                 # destructive: refused while instances exist; delete them first.\n\
                 undefine nick;\n"
        ));
    }

    #[test]
    fn a_file_edited_or_added_after_the_snapshot_makes_it_stale() {
        let dir = TempDir::new().expect("a directory");
        let migrations = TypeqlMigrations::new(first(), dir.path());
        migrations.generate("init").expect("generated");

        let by_hand = dir.path().join("typeql/0002_by_hand.up.tql");
        std::fs::write(&by_hand, "define entity other;\n").expect("written");
        let stale = migrations.check().expect_err("stale");
        assert!(
            matches!(stale, TypeqlMigrationError::Stale { .. }),
            "{stale:?}"
        );
        assert_eq!(Error::error_code(&stale), "TYPEQL_MIG_006");

        std::fs::remove_file(&by_hand).expect("removed");
        std::fs::write(
            dir.path().join("typeql/0001_other.up.tql"),
            read(&dir, "typeql/0001_init.up.tql"),
        )
        .expect("written");
        let stale = migrations.check().expect_err("stale");
        assert!(
            matches!(stale, TypeqlMigrationError::Stale { .. }),
            "{stale:?}"
        );
    }

    #[test]
    fn files_with_no_snapshot_are_stale_until_the_baseline_is_written() {
        let dir = TempDir::new().expect("a directory");
        std::fs::create_dir_all(dir.path().join("typeql")).expect("a directory");
        std::fs::write(
            dir.path().join("typeql/0001_by_hand.up.tql"),
            "define attribute name, value string; entity person, owns name @key;\n",
        )
        .expect("written");
        let migrations = TypeqlMigrations::new(first(), dir.path());

        let stale = migrations.check().expect_err("stale");
        assert!(
            matches!(&stale, TypeqlMigrationError::Stale { reason } if reason.contains("baseline")),
            "{stale:?}"
        );

        let snapshot = migrations.write_baseline().expect("written");
        assert_eq!(snapshot, dir.path().join("schema.tql"));
        migrations.check().expect("in sync");
    }

    #[test]
    fn a_name_that_is_no_file_name_is_refused_before_anything_is_read() {
        let migrations = TypeqlMigrations::new(first(), "/nowhere/at/all");
        let refused = migrations.generate("../escape").expect_err("refused");
        assert!(
            matches!(refused, TypeqlMigrationError::UnsafeName { .. }),
            "{refused:?}"
        );
    }

    #[test]
    fn a_run_under_regenerate_or_rebase_is_told_no_typedb_file_was_rewritten() {
        for mode in ["regenerate", "rebase"] {
            let notice = unsupported_mode(Some(mode)).expect("a notice");
            assert!(
                notice.starts_with(&format!("typeql: `fun migrate {mode}` rewrites SQL")),
                "{notice}"
            );
            assert!(notice.contains("no TypeDB file was rewritten"), "{notice}");
        }
        assert_eq!(unsupported_mode(None), None);
        assert_eq!(unsupported_mode(Some(" ")), None);
    }

    #[test]
    fn a_directory_that_is_not_there_holds_no_file() {
        let migrations = TypeqlMigrations::new(first(), "/nowhere/at/all");
        assert!(migrations.files().expect("no files").is_empty());
        assert_eq!(migrations.pending().expect("pending").len(), 3);
    }

    #[test]
    fn a_file_that_is_not_typeql_is_refused_by_its_name() {
        let dir = TempDir::new().expect("a directory");
        std::fs::create_dir_all(dir.path().join("typeql")).expect("a directory");
        std::fs::write(dir.path().join("typeql/0001_bad.up.tql"), "defin nothing")
            .expect("written");
        std::fs::write(dir.path().join("typeql/notes.txt"), "not a migration").expect("written");
        let refused = TypeqlMigrations::new(first(), dir.path())
            .files()
            .expect_err("refused");
        assert!(
            matches!(&refused, TypeqlMigrationError::Unparsable { reason } if reason.contains("0001_bad")),
            "{refused:?}"
        );
    }
}
