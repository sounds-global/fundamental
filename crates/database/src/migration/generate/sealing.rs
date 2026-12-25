//! Encrypted columns in a generated migration: each carries its marker
//! ([`SealedColumn`]), and a column that stays goes between plain and encrypted only through
//! a transition ([`StoredAs`]).

use fundamental_core::model::sql::SealedColumn;

use super::{Changes, SnapshotColumn, SnapshotTable};
use crate::migration::StoredAs;

impl SnapshotTable {
    /// What `column` holds, as the framework's checks on it say.
    pub(super) fn stored_as(&self, column: &str) -> StoredAs {
        StoredAs::of(column, |check| self.checks.contains_key(check))
    }
}

impl Changes {
    /// What the columns `table` keeps from `was`, the table before any rename, hold now.
    ///
    /// A column that became encrypted, or stopped being encrypted, in one step is refused:
    /// what is stored in it is not what the models would read. Through a transition it may
    /// ([`Self::converted`]). A column that holds ciphertext is not renamed, since a
    /// ciphertext is bound to the name of its column. A snapshot written before markers
    /// (`marked` unset) cannot say which columns were encrypted, so there each encrypted
    /// column is given its marker, which the database refuses while a stored value is no
    /// envelope.
    pub(super) fn sealing(
        &mut self,
        name: &str,
        (was, table): (&SnapshotTable, &SnapshotTable),
        renames: &[(String, String)],
        marked: bool,
    ) {
        for column in &table.columns {
            let before = renames
                .iter()
                .find(|(_, new)| *new == column.name)
                .map_or(column.name.as_str(), |(old, _)| old.as_str());
            if was.column(before).is_none() {
                continue;
            }
            let renamed = before != column.name;
            match (was.stored_as(before), table.stored_as(&column.name)) {
                (had, has) if had == has && !(renamed && has != StoredAs::Plain) => {}
                (StoredAs::Plain, StoredAs::Sealed) if !marked => {
                    self.statements.push(mark(name, column));
                }
                (StoredAs::Plain, StoredAs::Sealed) => {
                    self.refuse_resealed(name, became_encrypted(column, before));
                }
                (StoredAs::Sealed, StoredAs::Plain) => {
                    self.refuse_resealed(name, no_longer_encrypted(column, before));
                }
                _ if renamed => self.refuse(name, bound_to_its_name(column, before)),
                (had, has) => self.converted(name, &column.name, had, has),
            }
        }
    }
}

/// `column`, and the name it had before when it was renamed.
fn named(column: &SnapshotColumn, before: &str) -> String {
    if before == column.name {
        format!("column `{}`", column.name)
    } else {
        format!("column `{}`, which was `{before}`,", column.name)
    }
}

fn became_encrypted(column: &SnapshotColumn, before: &str) -> String {
    format!(
        "{} became encrypted, and what is stored in it is not ciphertext, so no stored value \
         would be read. Convert it in place: mark the field `sealing`, migrate, seal what is \
         stored with `seal_stored`, then remove `sealing`. Or keep the plain column, add the \
         encrypted one under another name, move each value to it through a repository, then \
         retire the plain one",
        named(column, before)
    )
}

fn no_longer_encrypted(column: &SnapshotColumn, before: &str) -> String {
    format!(
        "{} is no longer encrypted, and what is stored in it is ciphertext, which would be \
         read as the value. Convert it in place: keep the field a `String` marked \
         `unsealing`, migrate, open what is stored with `open_stored`, then remove \
         `unsealing`. Or keep the encrypted column, add the plain one under another name, \
         move each value to it through a repository, then retire the encrypted one",
        named(column, before)
    )
}

fn bound_to_its_name(column: &SnapshotColumn, before: &str) -> String {
    format!(
        "{} is encrypted, and a ciphertext is bound to the name of its column, so no stored \
         value would open under the new one; keep the name with `#[model(column = \
         \"{before}\")]`, or add a new column and move each value to it through a repository",
        named(column, before)
    )
}

/// The statement that gives the encrypted `column` of `table` its marker.
fn mark(table: &str, column: &SnapshotColumn) -> String {
    let marker = SealedColumn::new(&column.name);
    format!(
        "-- {} is encrypted: its marker lets only the envelope of a ciphertext in. Adding it\n\
         -- reads every row of {table} once, and fails while a stored value is no envelope.\n\
         ALTER TABLE {table} ADD {};",
        column.name,
        marker.constraint()
    )
}

#[cfg(test)]
mod tests {
    use fundamental_core::model::sql::ShardKind;

    use crate::migration::generate::{
        GenerateError, Snapshot, UndeclaredChange, check, next_statements, write_baseline,
        write_next,
    };
    use crate::migration::{
        EmbeddedMigration, EmbeddedMigrations, KeyPart, Lints, MigrationGuard, TableColumn,
        TableSchema,
    };

    const MARKER: &str = "CONSTRAINT fundamental_sealed_token CHECK (token ~ \
                          '^[{]\"ciphertext\":\"[A-Za-z0-9+/]+={0,2}\",\"key_id\":\"')";

    fn text(name: &str, nullable: bool) -> TableColumn {
        TableColumn {
            name: name.to_owned(),
            data_type: "TEXT".to_owned(),
            nullable,
            default: None,
            primary_key: false,
            unique: false,
        }
    }

    fn accounts(more: impl FnOnce(&mut TableSchema)) -> TableSchema {
        let mut table = TableSchema::new("accounts");
        table.add_column(text("id", false));
        table.set_key(KeyPart::parts(&[("id", Some(ShardKind::Hash))]));
        more(&mut table);
        table
    }

    /// The accounts with a `token` column that is plain text.
    fn plain() -> TableSchema {
        accounts(|table| table.add_column(text("token", true)))
    }

    /// The accounts with a `token` column that is encrypted.
    fn secret() -> TableSchema {
        accounts(|table| {
            table.add_column(text("token", true));
            table.seal_column("token");
        })
    }

    fn snapshot(table: TableSchema) -> Snapshot {
        Snapshot::of(&[table], None)
    }

    /// `table` as a snapshot written before markers holds it.
    fn unmarked(table: TableSchema) -> Snapshot {
        let mut written = snapshot(table);
        written.marks_encrypted = false;
        for table in written.tables.values_mut() {
            table.checks.clear();
        }
        written
    }

    fn next(before: &Snapshot, models: &Snapshot) -> Result<Vec<String>, Vec<UndeclaredChange>> {
        next_statements(before, models, &Lints::default())
    }

    fn resealed(before: TableSchema, models: TableSchema) -> String {
        let refused = next(&snapshot(before), &snapshot(models)).expect_err("refused");
        assert_eq!(refused.len(), 1, "{refused:?}");
        assert!(refused[0].resealed, "{refused:?}");
        assert_eq!(refused[0].table, "accounts");
        refused[0].reason.clone()
    }

    #[test]
    fn a_new_encrypted_column_is_added_with_its_marker_and_one_that_stays_changes_nothing() {
        let added = next(&snapshot(accounts(|_| {})), &snapshot(secret()));
        assert_eq!(
            added,
            Ok(vec![format!(
                "ALTER TABLE accounts ADD COLUMN IF NOT EXISTS token TEXT {MARKER};"
            )])
        );
        assert_eq!(
            next(&snapshot(accounts(|_| {})), &snapshot(plain())),
            Ok(vec![
                "ALTER TABLE accounts ADD COLUMN IF NOT EXISTS token TEXT;".to_owned()
            ]),
            "a plain column is added as it always was"
        );
        assert_eq!(
            next(&snapshot(secret()), &snapshot(secret())),
            Ok(Vec::new())
        );
    }

    #[test]
    fn a_new_table_declares_the_marker_of_each_encrypted_column() {
        let created = next(&Snapshot::default(), &snapshot(secret())).expect("written");
        assert_eq!(
            created,
            [format!(
                "CREATE TABLE IF NOT EXISTS accounts (\n    id TEXT NOT NULL,\n    token TEXT,\n    \
                 {MARKER},\n    PRIMARY KEY (id HASH)\n);"
            )]
        );
    }

    #[test]
    fn a_stored_column_that_became_encrypted_is_refused_by_its_name() {
        assert_eq!(
            resealed(plain(), secret()),
            "column `token` became encrypted, and what is stored in it is not ciphertext, so no \
             stored value would be read. Convert it in place: mark the field `sealing`, \
             migrate, seal what is stored with `seal_stored`, then remove `sealing`. Or keep \
             the plain column, add the encrypted one under another name, move each value to it \
             through a repository, then retire the plain one"
        );
    }

    #[test]
    fn a_stored_column_that_is_no_longer_encrypted_is_refused_by_its_name() {
        assert_eq!(
            resealed(secret(), plain()),
            "column `token` is no longer encrypted, and what is stored in it is ciphertext, \
             which would be read as the value. Convert it in place: keep the field a `String` \
             marked `unsealing`, migrate, open what is stored with `open_stored`, then remove \
             `unsealing`. Or keep the encrypted column, add the plain one under another name, \
             move each value to it through a repository, then retire the encrypted one"
        );
    }

    #[test]
    fn a_renamed_column_that_changes_whether_it_is_encrypted_is_refused_under_both_names() {
        let sealed_as_secret = accounts(|table| {
            table.add_column(text("secret", true));
            table.seal_column("secret");
            table.rename_column("secret", "token");
        });
        let reason = resealed(plain(), sealed_as_secret);
        assert!(
            reason.starts_with("column `secret`, which was `token`, became encrypted, and"),
            "{reason}"
        );
        let plain_as_note = accounts(|table| {
            table.add_column(text("note", true));
            table.rename_column("note", "token");
        });
        let reason = resealed(secret(), plain_as_note);
        assert!(
            reason.starts_with("column `note`, which was `token`, is no longer encrypted, and"),
            "{reason}"
        );
    }

    #[test]
    fn an_encrypted_column_keeps_the_name_its_ciphertext_is_bound_to() {
        let renamed = accounts(|table| {
            table.add_column(text("secret", true));
            table.seal_column("secret");
            table.rename_column("secret", "token");
        });
        let refused = next(&snapshot(secret()), &snapshot(renamed)).expect_err("refused");
        assert_eq!(refused.len(), 1, "{refused:?}");
        assert!(!refused[0].resealed, "{refused:?}");
        assert_eq!(
            refused[0].reason,
            "column `secret`, which was `token`, is encrypted, and a ciphertext is bound to the \
             name of its column, so no stored value would open under the new one; keep the name \
             with `#[model(column = \"token\")]`, or add a new column and move each value to it \
             through a repository"
        );
    }

    #[test]
    fn an_encrypted_column_the_model_retires_goes_with_its_marker() {
        let retired = accounts(|table| table.retire_column("token"));
        assert_eq!(
            next(&snapshot(secret()), &snapshot(retired)),
            Ok(vec![
                "ALTER TABLE accounts DROP COLUMN IF EXISTS token;".to_owned()
            ])
        );
        let gone = next(&snapshot(secret()), &snapshot(accounts(|_| {}))).expect_err("refused");
        assert_eq!(
            gone.len(),
            1,
            "only the column is named, not its marker: {gone:?}"
        );
        assert!(
            gone[0].reason.starts_with("column `token` is gone"),
            "{gone:?}"
        );
    }

    #[test]
    fn a_snapshot_written_before_markers_gains_one_for_every_encrypted_column() {
        let before = unmarked(secret());
        let written = next(&before, &snapshot(secret())).expect("written");
        assert_eq!(
            written,
            [format!(
                "-- token is encrypted: its marker lets only the envelope of a ciphertext in. \
                 Adding it\n-- reads every row of accounts once, and fails while a stored value \
                 is no envelope.\nALTER TABLE accounts ADD {MARKER};"
            )]
        );
        MigrationGuard::new(1_000, Lints::default(), &[])
            .inspect_sql(&[("0002_mark_encrypted", written.join("\n\n").as_str())])
            .expect("the guard accepts the marker");
        assert_eq!(
            next(&unmarked(plain()), &snapshot(plain())),
            Ok(Vec::new()),
            "a plain column needs nothing"
        );
    }

    #[test]
    fn the_guard_accepts_a_new_encrypted_column() {
        let added = next(&snapshot(accounts(|_| {})), &snapshot(secret())).expect("written");
        MigrationGuard::new(1_000, Lints::default(), &[])
            .inspect_sql(&[("0002_account_token", added.join("\n\n").as_str())])
            .expect("the guard accepts a column added with its marker");
    }

    #[test]
    fn a_snapshot_records_the_marker_and_reads_back_as_it_was_written() {
        let written = snapshot(secret());
        let file = written.to_file();
        assert!(file.contains("\"marks_encrypted\": true"), "{file}");
        assert!(
            file.contains("\"fundamental_sealed_token\": \"token ~ "),
            "{file}"
        );
        assert_eq!(Snapshot::from_file(&file).expect("a snapshot"), written);
        let before = unmarked(secret()).to_file();
        assert!(!before.contains("marks_encrypted"), "{before}");
    }

    #[test]
    fn a_marker_is_the_same_as_the_engine_stores_it() {
        let mut found = snapshot(secret());
        let stored =
            "((token ~ '^[{]\"ciphertext\":\"[A-Za-z0-9+/]+={0,2}\",\"key_id\":\"'::text))";
        for table in found.tables.values_mut() {
            let marker = table.checks.get_mut("fundamental_sealed_token");
            *marker.expect("the marker") = stored.to_owned();
        }
        assert_eq!(snapshot(secret()).differences(&found), Vec::new());
        let unmarked = snapshot(plain());
        let differences = snapshot(secret()).differences(&unmarked);
        assert_eq!(differences.len(), 1, "{differences:?}");
        assert!(
            differences[0]
                .to_string()
                .starts_with("accounts  check fundamental_sealed_token  expected token ~ "),
            "{}",
            differences[0]
        );
    }

    fn leak(text: String) -> &'static str {
        Box::leak(text.into_boxed_str())
    }

    fn set(
        dir: &std::path::Path,
        files: &[(&str, String)],
        tables: &'static [fn() -> TableSchema],
    ) -> EmbeddedMigrations {
        let migrations: Vec<EmbeddedMigration> = files
            .iter()
            .map(|(name, up)| EmbeddedMigration::new(leak((*name).to_owned()), leak(up.clone())))
            .collect();
        let snapshot =
            std::fs::read_to_string(dir.join("migrations/schema.json")).unwrap_or_default();
        EmbeddedMigrations::sql("accounts", Box::leak(migrations.into_boxed_slice()), tables)
            .generated(leak(snapshot), leak(dir.display().to_string()))
    }

    #[test]
    fn a_resealed_column_is_refused_by_its_code_before_anything_is_written() {
        let dir = tempfile::tempdir().expect("a directory");
        std::fs::create_dir_all(dir.path().join("migrations")).expect("migrations");
        let first = ("0001_accounts", "CREATE TABLE accounts (...);".to_owned());
        write_baseline(&set(dir.path(), std::slice::from_ref(&first), &[plain]))
            .expect("a baseline");
        let snapshot = std::fs::read_to_string(dir.path().join("migrations/schema.json"));

        let changed = set(dir.path(), std::slice::from_ref(&first), &[secret]);
        for refused in [
            check(&changed).expect_err("refused"),
            write_next(&changed, "seal_token")
                .map(|_| ())
                .expect_err("refused"),
        ] {
            assert!(
                matches!(&refused, GenerateError::Resealed { columns, .. } if columns.len() == 1),
                "{refused:?}"
            );
            let said = refused.to_string();
            assert!(
                said.starts_with(
                    "accounts: MIGRATE_025: the models change whether a stored column is \
                     encrypted:\n  accounts: column `token` became encrypted, and"
                ),
                "{said}"
            );
        }
        assert!(!dir.path().join("migrations/sql").exists(), "no file");
        let after = std::fs::read_to_string(dir.path().join("migrations/schema.json"));
        assert_eq!(after.expect("read"), snapshot.expect("read"));
    }

    #[test]
    fn a_refusal_that_is_not_only_a_resealing_names_every_change() {
        let dir = tempfile::tempdir().expect("a directory");
        std::fs::create_dir_all(dir.path().join("migrations")).expect("migrations");
        let first = ("0001_accounts", "CREATE TABLE accounts (...);".to_owned());
        fn stored() -> TableSchema {
            accounts(|table| {
                table.add_column(text("token", true));
                table.add_column(text("note", true));
            })
        }
        fn changed() -> TableSchema {
            accounts(|table| {
                table.add_column(text("token", true));
                table.seal_column("token");
            })
        }
        write_baseline(&set(dir.path(), std::slice::from_ref(&first), &[stored]))
            .expect("a baseline");
        let refused = check(&set(dir.path(), std::slice::from_ref(&first), &[changed]));
        match refused {
            Err(GenerateError::Refused { undeclared, .. }) => {
                assert_eq!(undeclared.len(), 2, "{undeclared:?}");
            }
            other => panic!("refused, not {other:?}"),
        }
    }

    #[test]
    fn a_deployment_from_before_markers_generates_them_once() {
        let dir = tempfile::tempdir().expect("a directory");
        let migrations = dir.path().join("migrations");
        std::fs::create_dir_all(&migrations).expect("migrations");
        let first = ("0001_accounts", "CREATE TABLE accounts (...);".to_owned());
        let mut before = unmarked(secret());
        before.parent = Some(crate::migration::content_hash(&first.1));
        std::fs::write(migrations.join("schema.json"), before.to_file()).expect("written");

        let models = set(dir.path(), std::slice::from_ref(&first), &[secret]);
        assert!(
            matches!(check(&models), Err(GenerateError::Pending { statements, .. })
                if statements.len() == 1 && statements[0].contains("ADD CONSTRAINT")),
            "the marker is pending"
        );
        let written = write_next(&models, "mark_encrypted").expect("written");
        let second = std::fs::read_to_string(&written).expect("the file");
        assert!(
            second.contains(&format!("ALTER TABLE accounts ADD {MARKER};")),
            "{second}"
        );
        let snapshot = std::fs::read_to_string(migrations.join("schema.json")).expect("read");
        assert!(snapshot.contains("\"marks_encrypted\": true"), "{snapshot}");

        let files = [first, ("0002_mark_encrypted", second)];
        check(&set(dir.path(), &files, &[secret])).expect("marked once, nothing is pending");
        let resealed = check(&set(dir.path(), &files, &[plain]));
        assert!(
            matches!(resealed, Err(GenerateError::Resealed { .. })),
            "from then on a column that changes is refused: {resealed:?}"
        );
    }
}
