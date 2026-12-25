//! A stored column converted between plain and encrypted where it is: the step into a
//! transition ([`StoredAs::Sealing`], [`StoredAs::Unsealing`]), which every stored value
//! passes, and the step out of one, which refuses, with what to run, while a stored value is
//! still in its old form.

use fundamental_core::model::ENVELOPE_PATTERN;

use super::{Changes, GenerateError};
use crate::migration::StoredAs;

impl Changes {
    /// The statements that take `column` of `table` from holding `had` to holding `has`,
    /// one of which is a transition.
    ///
    /// The column gets the check that says what it holds now and loses the one it had. A
    /// step that ends at envelopes only refuses first while a plain value remains, and one
    /// that ends at plain values while an envelope remains: neither changes anything then,
    /// so the failed migration is retried once the values are converted.
    pub(super) fn converted(&mut self, table: &str, column: &str, had: StoredAs, has: StoredAs) {
        let mut step = vec![format!("-- {column}: {}.", said(has))];
        match has {
            StoredAs::Sealed => step.push(still_plain(table, column)),
            StoredAs::Plain => step.push(still_sealed(table, column)),
            StoredAs::Sealing | StoredAs::Unsealing => {}
        }
        if let Some(check) = has.check(column) {
            step.push(format!(
                "ALTER TABLE {table} ADD CONSTRAINT {} CHECK ({});",
                check.name, check.expression
            ));
        }
        if let Some(check) = had.check(column) {
            step.push(format!(
                "ALTER TABLE {table} DROP CONSTRAINT IF EXISTS {};",
                check.name
            ));
        }
        // The comment heads the first statement, and each of the others stands alone.
        let first = step.drain(..2).collect::<Vec<_>>().join("\n");
        self.statements.push(first);
        self.statements.extend(step);
    }
}

/// What the step that ends at `has` does, for the comment above it.
fn said(has: StoredAs) -> &'static str {
    match has {
        StoredAs::Sealing => {
            "being sealed where it is, it holds plain values and envelopes until `seal_stored` \
             has sealed what is stored. Every value passes this check"
        }
        StoredAs::Unsealing => {
            "being unsealed where it is, it holds envelopes and plain values until \
             `open_stored` has opened what is stored. Every value passes this check"
        }
        StoredAs::Sealed => {
            "its values were sealed where they are. This refuses, changing nothing, while one \
             is still plain; the marker after it lets only the envelope of a ciphertext in"
        }
        StoredAs::Plain => {
            "its values were opened where they are. This refuses, changing nothing, while one \
             is still an envelope"
        }
    }
}

/// One statement that counts the rows of `table` matching `condition` and refuses with
/// `message`, whose `%` is the count, when there is one. It changes nothing either way, so
/// it can be run again.
pub(super) fn refusing(table: &str, condition: &str, message: &str) -> String {
    format!(
        "DO $$ DECLARE remaining bigint; BEGIN\n    SELECT count(*) INTO remaining FROM {table} \
         WHERE {condition};\n    IF remaining > 0 THEN\n        RAISE EXCEPTION '{message}', \
         remaining USING ERRCODE = 'check_violation';\n    END IF;\nEND $$;"
    )
}

/// The statement that refuses while `column` still holds a plain value.
fn still_plain(table: &str, column: &str) -> String {
    refusing(
        table,
        &format!("{column} IS NOT NULL AND {column} !~ '{ENVELOPE_PATTERN}'"),
        &format!(
            "{}: % value(s) stored in {table}.{column} are still plain text, so the column \
             cannot become an encrypted one. Seal what is stored with seal_stored on the \
             repository of its model, until stored_plain answers zero, then retry this \
             migration (migrate resolve --retry). Code that still declares the field a plain \
             String keeps writing plain text: it must be gone first",
            GenerateError::STILL_PLAIN
        ),
    )
}

/// The statement that refuses while `column` still holds an envelope.
fn still_sealed(table: &str, column: &str) -> String {
    refusing(
        table,
        &format!("{column} ~ '{ENVELOPE_PATTERN}'"),
        &format!(
            "{}: % value(s) stored in {table}.{column} are still ciphertext, which a plain \
             field would read as the value. Open what is stored with open_stored on the \
             repository of its model, until stored_sealed answers zero, then retry this \
             migration (migrate resolve --retry). Code that still declares the field \
             encrypted keeps writing ciphertext: it must be gone first",
            GenerateError::STILL_SEALED
        ),
    )
}

#[cfg(test)]
mod tests {
    use fundamental_core::model::sql::ShardKind;

    use crate::migration::generate::{
        Snapshot, UndeclaredChange, check, next_statements, write_baseline, write_next,
    };
    use crate::migration::{
        EmbeddedMigration, EmbeddedMigrations, KeyPart, Lints, MigrationGuard, StoredAs,
        TableColumn, TableSchema,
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

    fn plain() -> TableSchema {
        accounts(|_| {})
    }

    fn secret() -> TableSchema {
        accounts(|table| table.seal_column("token"))
    }

    fn sealing() -> TableSchema {
        accounts(|table| table.store_as("token", StoredAs::Sealing))
    }

    fn unsealing() -> TableSchema {
        accounts(|table| table.store_as("token", StoredAs::Unsealing))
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
    fn a_column_entering_a_transition_gets_a_check_every_value_passes() {
        assert_eq!(
            next(plain(), sealing()).expect("written"),
            [
                "-- token: being sealed where it is, it holds plain values and envelopes until \
                 `seal_stored` has sealed what is stored. Every value passes this check.\n\
                 ALTER TABLE accounts ADD CONSTRAINT fundamental_sealing_token CHECK (token ~ \
                 '^|fundamental-sealing');"
            ]
        );
        assert_eq!(
            next(secret(), unsealing()).expect("written"),
            [
                "-- token: being unsealed where it is, it holds envelopes and plain values \
                 until `open_stored` has opened what is stored. Every value passes this \
                 check.\nALTER TABLE accounts ADD CONSTRAINT fundamental_unsealing_token CHECK \
                 (token ~ '^|fundamental-unsealing');",
                "ALTER TABLE accounts DROP CONSTRAINT IF EXISTS fundamental_sealed_token;"
            ]
        );
        for state in [sealing, unsealing] {
            assert_eq!(next(state(), state()), Ok(Vec::new()));
            let file = snapshot(state()).to_file();
            let read = Snapshot::from_file(&file).expect("a snapshot");
            assert_eq!(
                next_statements(&read, &snapshot(state()), &Lints::default()),
                Ok(Vec::new()),
                "the snapshot records the transition: {file}"
            );
        }
    }

    #[test]
    fn a_sealing_ends_with_the_marker_behind_a_statement_that_counts_plain_values() {
        let written = next(sealing(), secret()).expect("written");
        assert_eq!(
            written,
            [
                format!(
                    "-- token: its values were sealed where they are. This refuses, changing \
                     nothing, while one is still plain; the marker after it lets only the \
                     envelope of a ciphertext in.\nDO $$ DECLARE remaining bigint; BEGIN\n    \
                     SELECT count(*) INTO remaining FROM accounts WHERE token IS NOT NULL AND \
                     token !~ {PATTERN};\n    IF remaining > 0 THEN\n        RAISE EXCEPTION \
                     'MIGRATE_026: % value(s) stored in accounts.token are still plain text, \
                     so the column cannot become an encrypted one. Seal what is stored with \
                     seal_stored on the repository of its model, until stored_plain answers \
                     zero, then retry this migration (migrate resolve --retry). Code that \
                     still declares the field a plain String keeps writing plain text: it \
                     must be gone first', \
                     remaining USING ERRCODE = 'check_violation';\n    END IF;\nEND $$;"
                ),
                format!(
                    "ALTER TABLE accounts ADD CONSTRAINT fundamental_sealed_token CHECK (token \
                     ~ {PATTERN});"
                ),
                "ALTER TABLE accounts DROP CONSTRAINT IF EXISTS fundamental_sealing_token;"
                    .to_owned(),
            ]
        );
        MigrationGuard::new(1_000, Lints::default(), &[])
            .inspect_sql(&[("0003_token_sealed", written[..2].join("\n\n").as_str())])
            .expect("the guard accepts the count and the marker");
    }

    #[test]
    fn an_unsealing_ends_behind_a_statement_that_counts_envelopes() {
        let written = next(unsealing(), plain()).expect("written");
        assert_eq!(
            written,
            [
                format!(
                    "-- token: its values were opened where they are. This refuses, changing \
                     nothing, while one is still an envelope.\nDO $$ DECLARE remaining bigint; \
                     BEGIN\n    SELECT count(*) INTO remaining FROM accounts WHERE token ~ \
                     {PATTERN};\n    IF remaining > 0 THEN\n        RAISE EXCEPTION \
                     'MIGRATE_027: % value(s) stored in accounts.token are still ciphertext, \
                     which a plain field would read as the value. Open what is stored with \
                     open_stored on the repository of its model, until stored_sealed answers \
                     zero, then retry this migration (migrate resolve --retry). Code that \
                     still declares the field encrypted keeps writing ciphertext: it must be \
                     gone first', \
                     remaining USING ERRCODE = 'check_violation';\n    END IF;\nEND $$;"
                ),
                "ALTER TABLE accounts DROP CONSTRAINT IF EXISTS fundamental_unsealing_token;"
                    .to_owned(),
            ]
        );
    }

    #[test]
    fn only_a_direct_change_between_plain_and_encrypted_is_refused_and_it_names_both_routes() {
        for (before, models, said, route) in [
            (plain(), secret(), "became encrypted", "`sealing`"),
            (secret(), plain(), "is no longer encrypted", "`unsealing`"),
        ] {
            let refused = next(before, models).expect_err("refused");
            assert_eq!(refused.len(), 1, "{refused:?}");
            assert!(refused[0].resealed, "{refused:?}");
            let reason = &refused[0].reason;
            assert!(reason.contains(said), "{reason}");
            assert!(reason.contains("Convert it in place"), "{reason}");
            assert!(reason.contains(route), "{reason}");
            assert!(reason.contains("under another name"), "{reason}");
        }
    }

    #[test]
    fn a_transition_turns_back_under_the_same_guards() {
        let back = next(sealing(), plain()).expect("written");
        assert!(back[0].contains("MIGRATE_027"), "{back:?}");
        assert_eq!(
            back[1],
            "ALTER TABLE accounts DROP CONSTRAINT IF EXISTS fundamental_sealing_token;"
        );
        let turned = next(sealing(), unsealing()).expect("written");
        assert_eq!(turned.len(), 2, "{turned:?}");
        assert!(!turned[0].contains("DO $$"), "{turned:?}");
        assert!(turned[0].contains("ADD CONSTRAINT fundamental_unsealing_token"));
        assert!(turned[1].contains("DROP CONSTRAINT IF EXISTS fundamental_sealing_token"));
        let resealed = next(unsealing(), secret()).expect("written");
        assert!(resealed[0].contains("MIGRATE_026"), "{resealed:?}");
        assert!(resealed[1].contains("ADD CONSTRAINT fundamental_sealed_token"));
        assert!(resealed[2].contains("DROP CONSTRAINT IF EXISTS fundamental_unsealing_token"));
    }

    #[test]
    fn a_new_column_in_transition_is_added_with_its_check() {
        let none = accounts(|table| table.columns.retain(|name, _| name != "token"));
        assert_eq!(
            next(none, sealing()).expect("written"),
            [
                "ALTER TABLE accounts ADD COLUMN IF NOT EXISTS token TEXT CONSTRAINT \
                 fundamental_sealing_token CHECK (token ~ '^|fundamental-sealing');"
            ]
        );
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

    /// Writes each of `steps` as the next migration after a baseline at `start`, checks the
    /// models against their files after each, and gives the last file written.
    fn written(start: Tables, steps: [(&'static str, Tables); 2]) -> String {
        let dir = tempfile::tempdir().expect("a directory");
        std::fs::create_dir_all(dir.path().join("migrations")).expect("migrations");
        let mut files = vec![("0001_accounts", "CREATE TABLE accounts (...);".to_owned())];
        write_baseline(&set(dir.path(), &files, start)).expect("a baseline");
        for (name, tables) in steps {
            let written = write_next(&set(dir.path(), &files, tables), &name[5..]);
            let written = written.expect("written");
            assert!(written.ends_with(format!("{name}.up.sql")), "{written:?}");
            files.push((name, std::fs::read_to_string(&written).expect("the file")));
            check(&set(dir.path(), &files, tables))
                .expect("the models are their migrations, and the guard passes their drops");
        }
        files.remove(2).1
    }

    #[test]
    fn each_conversion_is_written_file_by_file_and_its_drops_are_the_models_own() {
        let sealed = written(
            &[plain],
            [
                ("0002_token_sealing", &[sealing]),
                ("0003_token_sealed", &[secret]),
            ],
        );
        assert!(sealed.contains("MIGRATE_026"), "{sealed}");
        let opened = written(
            &[secret],
            [
                ("0002_token_unsealing", &[unsealing]),
                ("0003_token_plain", &[plain]),
            ],
        );
        assert!(opened.contains("MIGRATE_027"), "{opened}");
    }
}
