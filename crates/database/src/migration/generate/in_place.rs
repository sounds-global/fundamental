//! A stored column converted between plain and encrypted where it is
//! ([`InPlace`](crate::migration::InPlace)): the statements that end each conversion, each
//! refusing, with what to run, while a stored value is still in its old form.

use fundamental_core::model::ENVELOPE_PATTERN;
use fundamental_core::model::sql::SealedColumn;

use super::sealing::{named, no_longer_encrypted};
use super::{Changes, GenerateError, SnapshotColumn, SnapshotTable};

impl Changes {
    /// The marker of `column`, declared sealed in place: a statement that refuses while a
    /// plain value remains, then the marker.
    pub(super) fn sealed_in_place(&mut self, table: &str, column: &str) {
        self.statements.push(format!(
            "-- {column} was sealed in place. This refuses, changing nothing, while a stored \
             value is still\n-- plain; the marker after it lets only the envelope of a \
             ciphertext in.\n{}",
            refusing(
                table,
                &format!("{column} IS NOT NULL AND {column} !~ '{ENVELOPE_PATTERN}'"),
                &format!(
                    "{}: {table}.{column} still holds plain values. Seal them with \
                     seal_stored on the repository of its model, then apply this migration again",
                    GenerateError::STILL_PLAIN
                ),
            )
        ));
        self.statements.push(format!(
            "ALTER TABLE {table} ADD {};",
            SealedColumn::new(column).constraint()
        ));
    }

    /// A stored `column` that carries no marker now, and carried one before when `sealed`.
    ///
    /// Being unsealed in place it loses its marker; declared unsealed in place after that,
    /// one statement refuses while an envelope remains. Anything else that takes a marker
    /// away, or ends an unsealing without saying so, is refused.
    pub(super) fn unmarked(
        &mut self,
        name: &str,
        (column, before): (&SnapshotColumn, &str),
        sealed: bool,
        (was, table): (&SnapshotTable, &SnapshotTable),
    ) {
        let here = before == column.name;
        let was_unsealing = was.unsealing.contains(before);
        if here && table.in_place.unsealing.contains(&column.name) {
            if sealed || !was_unsealing {
                self.statements.push(unmark(name, &column.name));
            }
        } else if sealed {
            self.refuse_resealed(name, no_longer_encrypted(column, before));
        } else if was_unsealing && here && table.in_place.unsealed.contains(&column.name) {
            self.statements.push(unsealed_in_place(name, &column.name));
        } else if was_unsealing {
            self.refuse_resealed(name, still_unsealing(column, before));
        }
    }
}

/// One statement that refuses with `message` while a row of `table` matches `condition`,
/// and changes nothing either way, so it can be run again.
fn refusing(table: &str, condition: &str, message: &str) -> String {
    format!(
        "DO $$ BEGIN\n    IF EXISTS (SELECT 1 FROM {table} WHERE {condition}) THEN\n        \
         RAISE EXCEPTION '{message}' USING ERRCODE = 'check_violation';\n    END IF;\nEND $$;"
    )
}

/// The statement that takes the marker of `column`, which is being unsealed in place.
fn unmark(table: &str, column: &str) -> String {
    format!(
        "-- {column} is being unsealed in place: from here on it takes plain values too.\n\
         ALTER TABLE {table} DROP CONSTRAINT IF EXISTS {};",
        SealedColumn::new(column).check_name()
    )
}

/// The statement that ends the unsealing of `column`: it refuses while an envelope remains.
fn unsealed_in_place(table: &str, column: &str) -> String {
    format!(
        "-- {column} was unsealed in place. This refuses, changing nothing, while a stored \
         value is still\n-- an envelope.\n{}",
        refusing(
            table,
            &format!("{column} ~ '{ENVELOPE_PATTERN}'"),
            &format!(
                "{}: {table}.{column} still holds envelopes. Open them with \
                 unseal_stored on the repository of its model while the field is unsealing, \
                 then apply this migration again",
                GenerateError::STILL_SEALED
            ),
        )
    )
}

fn still_unsealing(column: &SnapshotColumn, before: &str) -> String {
    format!(
        "{} was being unsealed in place, and the models no longer say so while it may still \
         hold ciphertext, which would be read as the value. Keep the field \
         `#[model(unsealing)]` until `unseal_stored` leaves no envelope, then make it plain \
         and declare it `#[model(unsealed_in_place)]`",
        named(column, before)
    )
}

#[cfg(test)]
mod tests {
    use fundamental_core::model::sql::ShardKind;

    use crate::migration::generate::{
        Snapshot, UndeclaredChange, check, next_statements, write_baseline, write_next,
    };
    use crate::migration::{
        EmbeddedMigration, EmbeddedMigrations, KeyPart, Lints, MigrationGuard, TableColumn,
        TableSchema,
    };

    const PATTERN: &str = "'^[{]\"ciphertext\":\"[A-Za-z0-9+/]+={0,2}\",\"key_id\":\"'";

    fn accounts(more: impl FnOnce(&mut TableSchema)) -> TableSchema {
        let text = |name: &str, nullable| TableColumn {
            name: name.to_owned(),
            data_type: "TEXT".to_owned(),
            nullable,
            default: None,
            primary_key: false,
            unique: false,
        };
        let mut table = TableSchema::new("accounts");
        table.add_column(text("id", false));
        table.add_column(text("token", true));
        table.set_key(KeyPart::parts(&[("id", Some(ShardKind::Hash))]));
        more(&mut table);
        table
    }

    /// The token stored plain, as a `String` field and as one that is `sealing`.
    fn plain() -> TableSchema {
        accounts(|_| {})
    }

    fn secret() -> TableSchema {
        accounts(|table| table.seal_column("token"))
    }

    fn sealed_in_place() -> TableSchema {
        accounts(|table| {
            table.seal_column("token");
            table.seal_in_place("token");
        })
    }

    fn unsealing() -> TableSchema {
        accounts(|table| table.unsealing("token"))
    }

    fn unsealed_in_place() -> TableSchema {
        accounts(|table| table.unseal_in_place("token"))
    }

    fn snapshot(table: TableSchema) -> Snapshot {
        Snapshot::of(&[table], None)
    }

    fn next(
        before: TableSchema,
        models: TableSchema,
    ) -> Result<Vec<String>, Vec<UndeclaredChange>> {
        next_statements(&snapshot(before), &snapshot(models), &Lints::default())
    }

    #[test]
    fn a_column_being_sealed_is_a_plain_column_to_its_migrations() {
        assert_eq!(next(plain(), plain()), Ok(Vec::new()));
    }

    #[test]
    fn a_column_sealed_in_place_gains_its_marker_behind_a_statement_that_refuses_plain_values() {
        let written = next(plain(), sealed_in_place()).expect("written");
        assert_eq!(
            written,
            [
                format!(
                    "-- token was sealed in place. This refuses, changing nothing, while a \
                     stored value is still\n-- plain; the marker after it lets only the \
                     envelope of a ciphertext in.\nDO $$ BEGIN\n    IF EXISTS (SELECT 1 FROM \
                     accounts WHERE token IS NOT NULL AND token !~ {PATTERN}) THEN\n        \
                     RAISE EXCEPTION 'MIGRATE_026: accounts.token still holds plain values. \
                     Seal them with seal_stored on the repository of its model, then apply \
                     this migration again' USING ERRCODE = 'check_violation';\n    END IF;\n\
                     END $$;"
                ),
                format!(
                    "ALTER TABLE accounts ADD CONSTRAINT fundamental_sealed_token CHECK (token \
                     ~ {PATTERN});"
                ),
            ]
        );
        MigrationGuard::new(1_000, Lints::default(), &[])
            .inspect_sql(&[("0002_token_sealed", written.join("\n\n").as_str())])
            .expect("the guard accepts both statements");
        assert_eq!(
            next(sealed_in_place(), sealed_in_place()),
            Ok(Vec::new()),
            "the declaration stays and does nothing once the marker is there"
        );
        assert_eq!(next(sealed_in_place(), secret()), Ok(Vec::new()));
    }

    #[test]
    fn a_column_being_unsealed_loses_its_marker_once() {
        let written = next(secret(), unsealing()).expect("written");
        assert_eq!(
            written,
            [
                "-- token is being unsealed in place: from here on it takes plain values too.\n\
              ALTER TABLE accounts DROP CONSTRAINT IF EXISTS fundamental_sealed_token;"
            ]
        );
        let file = snapshot(unsealing()).to_file();
        assert!(
            file.contains("\"unsealing\": [\n        \"token\""),
            "{file}"
        );
        let read = Snapshot::from_file(&file).expect("a snapshot");
        let again = next_statements(&read, &snapshot(unsealing()), &Lints::default());
        assert_eq!(again, Ok(Vec::new()));
    }

    #[test]
    fn a_column_unsealed_in_place_is_checked_for_envelopes_once() {
        let written = next(unsealing(), unsealed_in_place()).expect("written");
        assert_eq!(
            written,
            [format!(
                "-- token was unsealed in place. This refuses, changing nothing, while a \
                 stored value is still\n-- an envelope.\nDO $$ BEGIN\n    IF EXISTS (SELECT 1 \
                 FROM accounts WHERE token ~ {PATTERN}) THEN\n        RAISE EXCEPTION \
                 'MIGRATE_027: accounts.token still holds envelopes. Open them with \
                 unseal_stored on the repository of its model while the field is unsealing, \
                 then apply this migration again' USING ERRCODE = 'check_violation';\n    END \
                 IF;\nEND $$;"
            )]
        );
        MigrationGuard::new(1_000, Lints::default(), &[])
            .inspect_sql(&[("0003_token_unsealed", written.join("\n\n").as_str())])
            .expect("the guard accepts the statement");
        assert_eq!(
            next(unsealed_in_place(), unsealed_in_place()),
            Ok(Vec::new())
        );
        assert_eq!(next(plain(), unsealed_in_place()), Ok(Vec::new()));
    }

    #[test]
    fn a_conversion_that_skips_a_step_is_refused() {
        for (before, models, said) in [
            (plain(), secret(), "became encrypted"),
            (secret(), plain(), "is no longer encrypted"),
            (secret(), unsealed_in_place(), "is no longer encrypted"),
            (unsealing(), plain(), "was being unsealed in place"),
            (unsealing(), secret(), "became encrypted"),
        ] {
            let refused = next(before, models).expect_err("refused");
            assert_eq!(refused.len(), 1, "{refused:?}");
            assert!(refused[0].resealed, "{refused:?}");
            assert!(refused[0].reason.contains(said), "{refused:?}");
        }
    }

    #[test]
    fn an_unsealing_turned_back_is_sealed_in_place_again() {
        let written = next(unsealing(), sealed_in_place()).expect("written");
        assert_eq!(written.len(), 2, "{written:?}");
        assert!(written[1].contains("ADD CONSTRAINT fundamental_sealed_token"));
    }

    type Tables = &'static [fn() -> TableSchema];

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
    fn an_unsealing_is_written_file_by_file_and_its_drop_is_the_models_own() {
        let dir = tempfile::tempdir().expect("a directory");
        std::fs::create_dir_all(dir.path().join("migrations")).expect("migrations");
        let mut files = vec![("0001_accounts", "CREATE TABLE accounts (...);".to_owned())];
        write_baseline(&set(dir.path(), &files, &[secret])).expect("a baseline");

        let steps: [(&str, Tables); 2] = [
            ("0002_token_unsealing", &[unsealing]),
            ("0003_token_unsealed", &[unsealed_in_place]),
        ];
        for (name, tables) in steps {
            let written = write_next(&set(dir.path(), &files, tables), &name[5..]);
            let written = written.expect("written");
            assert!(written.ends_with(format!("{name}.up.sql")), "{written:?}");
            files.push((name, std::fs::read_to_string(&written).expect("the file")));
            check(&set(dir.path(), &files, tables)).expect("the models are their migrations");
        }
        assert!(
            files[1]
                .1
                .contains("DROP CONSTRAINT IF EXISTS fundamental_sealed_token")
        );
        assert!(files[2].1.contains("MIGRATE_027"));
    }
}
