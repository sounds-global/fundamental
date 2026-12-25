//! What a table's ciphertexts are sealed to, in a generated migration: the bound columns of
//! their row, which change only through a rebinding ([`Rebinding`]).

use std::collections::BTreeSet;

use fundamental_core::model::ENVELOPE_PATTERN;
use fundamental_core::model::sql::Rebinding;

use super::in_place::refusing;
use super::{Changes, GenerateError, SnapshotTable};
use crate::migration::StoredAs;

impl SnapshotTable {
    /// The id of the binding its rows are moving to, while it is rebinding.
    pub(super) fn rebinding(&self) -> Option<&str> {
        self.checks
            .keys()
            .find_map(|check| Rebinding::of_check(check))
    }

    /// Its columns that hold envelopes: encrypted, or converted in place.
    fn envelope_columns(&self) -> Vec<&str> {
        let columns = self.columns.iter().map(|column| column.name.as_str());
        columns
            .filter(|column| self.stored_as(column) != StoredAs::Plain)
            .collect()
    }
}

impl Changes {
    /// What the ciphertexts of `table` are sealed to, against `was`, the table as its
    /// migrations left it.
    ///
    /// A ciphertext opens only for the bound columns it was sealed to, so a model that
    /// changes them without a rebinding is refused: a bound column retired, renamed, made
    /// `unbound` or encrypted, or a column that enters the binding with values. Entering a
    /// rebinding records it with a check every row passes; ending one refuses while a row is
    /// still sealed to the columns before.
    pub(super) fn binding(&mut self, name: &str, was: &SnapshotTable, table: &SnapshotTable) {
        match (was.rebinding(), table.rebinding()) {
            (None, None) => self.bound_as_before(name, was, table),
            (None, Some(id)) => self.rebinding_entered(name, id, was, table),
            (Some(old), Some(new)) if old == new => {}
            (Some(_), Some(_)) => self.refuse_rebound(
                name,
                "its rows are being rebound, and the models change what they are sealed to \
                 again; end the rebinding first: run `rebind` until `rebind_pending` answers \
                 zero, remove `rebinding`, migrate, then declare the next one"
                    .to_owned(),
            ),
            (Some(id), None) => self.rebinding_ended(name, id, was, table),
        }
    }

    /// Refuses a binding that changed with no rebinding declared.
    fn bound_as_before(&mut self, name: &str, was: &SnapshotTable, table: &SnapshotTable) {
        // A snapshot written before bindings were recorded cannot say what changed.
        let (Some(had), Some(has)) = (&was.bound, &table.bound) else {
            return;
        };
        let left: Vec<&str> = had.difference(has).map(String::as_str).collect();
        // A column added nullable with no default is `NULL` in every stored row, and a
        // `NULL` is no part of a binding.
        let entered: Vec<&str> = has
            .difference(had)
            .map(String::as_str)
            .filter(|column| {
                let added = was.column(column).is_none() && !table.renamed.contains_key(*column);
                let null = table
                    .column(column)
                    .is_some_and(|column| column.nullable && column.default.is_none());
                !(added && null)
            })
            .collect();
        if !left.is_empty() || !entered.is_empty() {
            self.refuse_rebound(name, changed(&left, &entered));
        }
    }

    /// The step into a rebinding: the check that records it.
    fn rebinding_entered(
        &mut self,
        name: &str,
        id: &str,
        was: &SnapshotTable,
        table: &SnapshotTable,
    ) {
        if let (Some(had), Some(before)) = (&was.bound, &table.bound_before)
            && had != before
        {
            self.refuse_rebound(name, misdeclared(had, before));
            return;
        }
        self.statements.push(format!(
            "-- {name}: what its ciphertexts are sealed to is changing. Its rows are sealed \
             some to the columns before and some to the new ones until `rebind` has moved \
             them all. Every row passes this check.\nALTER TABLE {name} ADD CONSTRAINT {} \
             CHECK ({});",
            Rebinding::check_name(id),
            Rebinding::EXPRESSION
        ));
    }

    /// The step out of a rebinding: a statement that refuses while a row is still sealed to
    /// the columns before, then the check dropped.
    fn rebinding_ended(
        &mut self,
        name: &str,
        id: &str,
        was: &SnapshotTable,
        table: &SnapshotTable,
    ) {
        if let (Some(had), Some(has)) = (&was.bound, &table.bound)
            && had != has
        {
            self.refuse_rebound(
                name,
                "its rows were being rebound, and the models now seal them to other columns \
                 than that rebinding moved them to; remove `rebinding` and change nothing \
                 else, migrate, then declare the next rebinding"
                    .to_owned(),
            );
            return;
        }
        let columns = table.envelope_columns();
        if !columns.is_empty() {
            self.statements.push(format!(
                "-- {name}: its rows were rebound. This refuses, changing nothing, while one is \
                 still sealed to the columns before.\n{}",
                still_bound(name, id, &columns)
            ));
        }
        self.statements.push(format!(
            "ALTER TABLE {name} DROP CONSTRAINT IF EXISTS {};",
            Rebinding::check_name(id)
        ));
    }
}

fn listed(columns: impl IntoIterator<Item = impl AsRef<str>>) -> String {
    let columns: Vec<String> = columns
        .into_iter()
        .map(|column| format!("`{}`", column.as_ref()))
        .collect();
    columns.join(", ")
}

fn changed(left: &[&str], entered: &[&str]) -> String {
    let mut what = Vec::new();
    if !left.is_empty() {
        what.push(format!("no longer bound: {}", listed(left)));
    }
    if !entered.is_empty() {
        what.push(format!("newly bound: {}", listed(entered)));
    }
    format!(
        "what its encrypted columns are sealed to changed ({}), and a stored ciphertext opens \
         only for the bound columns it was sealed to, so no stored value would open again. \
         Rebind the rows first: keep each column that leaves the binding on the model as \
         `#[model(unbound, rebinding)]`, mark each that enters it `#[model(rebinding)]`, \
         migrate, run `rebind` on the model's repository until `rebind_pending` answers zero, \
         then remove `rebinding`. A column that left the binding is retired, or encrypted, \
         from then on; a bound column is renamed by adding the new one and retiring the old, \
         each that way. A column that is to stay out of the binding is `#[model(unbound)]`",
        what.join("; ")
    )
}

fn misdeclared(had: &BTreeSet<String>, before: &BTreeSet<String>) -> String {
    format!(
        "the model says its ciphertexts were sealed to {} before this rebinding, and its \
         migrations sealed them to {}, so no stored value would open. Mark `rebinding` on \
         exactly the columns that enter or leave the binding, and change no other",
        listed(before),
        listed(had)
    )
}

/// The statement that refuses while a row of `table` holds, in one of `columns`, an envelope
/// without the mark of the binding `id`.
fn still_bound(table: &str, id: &str, columns: &[&str]) -> String {
    let mark = Rebinding::pattern(id);
    let unmarked: Vec<String> = columns
        .iter()
        .map(|column| format!("({column} ~ '{ENVELOPE_PATTERN}' AND {column} !~ '{mark}')"))
        .collect();
    refusing(
        table,
        &unmarked.join(" OR "),
        &format!(
            "{}: % row(s) of {table} hold a value still sealed to the columns before. Rebind \
             what is stored with rebind on the repository of its model, until rebind_pending \
             answers zero, then retry this migration (migrate resolve --retry). Code deployed \
             before the model was rebinding keeps sealing to the columns before: it must be \
             gone first",
            GenerateError::STILL_BOUND
        ),
    )
}

#[cfg(test)]
mod tests {
    use fundamental_core::model::sql::{Rebinding, ShardKind};

    use crate::migration::generate::{
        GenerateError, Snapshot, UndeclaredChange, check, next_statements, write_baseline,
        write_next,
    };
    use crate::migration::{
        EmbeddedMigration, EmbeddedMigrations, KeyPart, Lints, TableColumn, TableSchema,
    };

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

    /// The members: an id, a tenant, a region and an encrypted email, sealed to `bound`.
    fn members(bound: &[&str], more: impl FnOnce(&mut TableSchema)) -> TableSchema {
        let mut table = TableSchema::new("members");
        table.add_column(text("id", false));
        table.add_column(text("tenant", false));
        table.add_column(text("region", true));
        table.add_column(text("email", true));
        table.set_key(KeyPart::parts(&[("id", Some(ShardKind::Hash))]));
        table.seal_column("email");
        table.bind(bound);
        more(&mut table);
        table
    }

    fn all() -> TableSchema {
        members(&["id", "tenant", "region"], |_| {})
    }

    /// `region` is leaving the binding.
    fn leaving() -> TableSchema {
        members(&["id", "tenant"], |table| {
            table.rebind_from(&["id", "tenant", "region"]);
        })
    }

    fn left() -> TableSchema {
        members(&["id", "tenant"], |_| {})
    }

    fn next(
        before: TableSchema,
        models: TableSchema,
    ) -> Result<Vec<String>, Vec<UndeclaredChange>> {
        let before = Snapshot::of(&[before], None);
        next_statements(&before, &Snapshot::of(&[models], None), &Lints::default())
    }

    fn refused(before: TableSchema, models: TableSchema) -> String {
        let refused = next(before, models).expect_err("refused");
        assert_eq!(refused.len(), 1, "{refused:?}");
        assert!(refused[0].rebound && !refused[0].resealed, "{refused:?}");
        refused[0].reason.clone()
    }

    #[test]
    fn a_bound_column_made_unbound_is_refused_with_the_route() {
        let reason = refused(all(), left());
        assert!(reason.contains("no longer bound: `region`"), "{reason}");
        assert!(
            reason.contains("`#[model(unbound, rebinding)]`"),
            "{reason}"
        );
        assert!(reason.contains("`rebind`"), "{reason}");
    }

    #[test]
    fn a_bound_column_retired_is_refused_before_its_drop_is_written() {
        let retired = members(&["id", "tenant"], |table| {
            table.columns.remove("region");
            table.column_order.retain(|column| column != "region");
            table.retired.columns.push("region".to_owned());
        });
        let reason = refused(all(), retired);
        assert!(reason.contains("no longer bound: `region`"), "{reason}");
    }

    #[test]
    fn a_bound_column_renamed_is_refused_under_both_names() {
        let renamed = members(&["id", "tenant", "area"], |table| {
            table.columns.remove("region");
            table.column_order.retain(|column| column != "region");
            table.add_column(text("area", true));
            table.renamed.insert("area".to_owned(), "region".to_owned());
        });
        let reason = refused(all(), renamed);
        assert!(reason.contains("no longer bound: `region`"), "{reason}");
        assert!(reason.contains("newly bound: `area`"), "{reason}");
    }

    #[test]
    fn a_column_that_enters_the_binding_with_values_is_refused() {
        let reason = refused(left(), all());
        assert!(reason.contains("newly bound: `region`"), "{reason}");
        let defaulted = members(&["id", "tenant", "region", "plan"], |table| {
            let mut plan = text("plan", false);
            plan.default = Some("'free'".to_owned());
            table.add_column(plan);
        });
        let reason = refused(all(), defaulted);
        assert!(reason.contains("newly bound: `plan`"), "{reason}");
    }

    #[test]
    fn a_bound_column_that_becomes_encrypted_is_refused() {
        let sealing = members(&["id", "tenant"], |table| {
            table.store_as("region", crate::migration::StoredAs::Sealing);
        });
        let reason = refused(all(), sealing);
        assert!(reason.contains("no longer bound: `region`"), "{reason}");
    }

    #[test]
    fn a_nullable_column_added_with_no_default_binds_no_stored_row() {
        let added = members(&["id", "tenant", "region", "note"], |table| {
            table.add_column(text("note", true));
        });
        assert_eq!(
            next(all(), added),
            Ok(vec![
                "ALTER TABLE members ADD COLUMN IF NOT EXISTS note TEXT;".to_owned()
            ])
        );
    }

    #[test]
    fn a_snapshot_from_before_bindings_were_recorded_refuses_nothing() {
        let mut before = Snapshot::of(&[all()], None);
        for table in before.tables.values_mut() {
            table.bound = None;
        }
        let file = before.to_file();
        assert!(!file.contains("\"bound\""), "{file}");
        let models = Snapshot::of(&[left()], None);
        assert_eq!(
            next_statements(&before, &models, &Lints::default()),
            Ok(Vec::new())
        );
        let recorded = Snapshot::from_file(&models.to_file()).expect("a snapshot");
        let bound = recorded.tables["members"].bound.clone().expect("recorded");
        assert_eq!(bound.into_iter().collect::<Vec<_>>(), ["id", "tenant"]);
    }

    #[test]
    fn a_rebinding_is_recorded_then_ended_behind_a_statement_that_counts_rows() {
        let id = Rebinding::id("members", &["id", "tenant"]);
        let entered = next(all(), leaving()).expect("written");
        assert_eq!(entered.len(), 1, "{entered:?}");
        assert!(
            entered[0].ends_with(&format!(
                "ALTER TABLE members ADD CONSTRAINT fundamental_rebinding_{id} CHECK (true);"
            )),
            "{entered:?}"
        );
        assert_eq!(next(leaving(), leaving()), Ok(Vec::new()));

        let ended = next(leaving(), left()).expect("written");
        assert_eq!(ended.len(), 2, "{ended:?}");
        assert!(
            ended[0].contains(&format!(
                "WHERE (email ~ '^[{{]\"ciphertext\":\"[A-Za-z0-9+/]+={{0,2}}\",\"key_id\":\"' \
                 AND email !~ ',\"binding\":\"{id}\"[}}]$');"
            )),
            "{ended:?}"
        );
        assert!(
            ended[0].contains("MIGRATE_029: % row(s) of members hold a value still sealed"),
            "{ended:?}"
        );
        assert_eq!(
            ended[1],
            format!("ALTER TABLE members DROP CONSTRAINT IF EXISTS fundamental_rebinding_{id};")
        );
    }

    #[test]
    fn a_rebinding_says_exactly_what_its_migrations_sealed_the_rows_to() {
        let misdeclared = members(&["id", "tenant"], |table| {
            table.rebind_from(&["id", "tenant", "region", "email_domain"]);
        });
        let reason = refused(all(), misdeclared);
        assert!(reason.contains("its migrations sealed them to"), "{reason}");
        let again = members(&["id"], |table| table.rebind_from(&["id", "tenant"]));
        let reason = refused(leaving(), again);
        assert!(reason.contains("end the rebinding first"), "{reason}");
        let other = members(&["id"], |_| {});
        let reason = refused(leaving(), other);
        assert!(
            reason.contains("remove `rebinding` and change nothing else"),
            "{reason}"
        );
    }

    type Tables = &'static [fn() -> TableSchema];

    fn leak(text: String) -> &'static str {
        Box::leak(text.into_boxed_str())
    }

    fn set(dir: &std::path::Path, files: &[(&str, String)], tables: Tables) -> EmbeddedMigrations {
        let migrations: Vec<EmbeddedMigration> = files
            .iter()
            .map(|(name, up)| EmbeddedMigration::new(leak((*name).to_owned()), leak(up.clone())))
            .collect();
        let snapshot =
            std::fs::read_to_string(dir.join("migrations/schema.json")).unwrap_or_default();
        EmbeddedMigrations::sql("members", Box::leak(migrations.into_boxed_slice()), tables)
            .generated(leak(snapshot), leak(dir.display().to_string()))
    }

    #[test]
    fn a_rebinding_is_written_file_by_file_and_a_change_without_one_has_its_own_error() {
        let dir = tempfile::tempdir().expect("a directory");
        std::fs::create_dir_all(dir.path().join("migrations")).expect("migrations");
        let mut files = vec![("0001_members", "CREATE TABLE members (...);".to_owned())];
        write_baseline(&set(dir.path(), &files, &[all])).expect("a baseline");

        let refused = write_next(&set(dir.path(), &files, &[left]), "region_unbound");
        let refused = refused.expect_err("refused");
        assert!(
            matches!(&refused, GenerateError::Rebound { tables, .. } if tables.len() == 1),
            "{refused:?}"
        );
        assert!(
            refused.to_string().starts_with(
                "members: MIGRATE_028: the models change what stored ciphertexts are sealed to:"
            ),
            "{refused}"
        );

        let steps: [(&str, Tables); 2] = [
            ("0002_region_leaving", &[leaving]),
            ("0003_region_left", &[left]),
        ];
        for (name, tables) in steps {
            let written = write_next(&set(dir.path(), &files, tables), &name[5..]);
            let written = written.expect("written");
            files.push((name, std::fs::read_to_string(&written).expect("the file")));
            check(&set(dir.path(), &files, tables))
                .expect("the models are their migrations, and the guard passes the drop");
        }
        assert!(files[2].1.contains("MIGRATE_029"), "{}", files[2].1);
    }
}
