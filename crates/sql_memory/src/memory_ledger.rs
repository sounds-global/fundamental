//! Which migrations a [`MemoryDatabase`](crate::MemoryDatabase) has applied, and the tables
//! they leave.

use std::collections::BTreeSet;

use fundamental_db::migration::ddl::{DdlStatement, recognise_all};
use fundamental_db::migration::{content_hash, split_statements};
use fundamental_sql::SqlError;
use tracing::{debug, info, warn};

/// The record a memory database keeps in place of the engine's ledger and catalog.
#[derive(Default)]
pub(crate) struct MemoryLedger {
    /// `(name, content hash)`, in the order applied.
    applied: Vec<(String, String)>,
    tables: BTreeSet<String>,
}

impl MemoryLedger {
    pub(crate) fn apply(&mut self, migrations: &[(&str, &str)]) -> Result<Vec<String>, SqlError> {
        // Every hash is compared before anything is recorded, as the engine's migrator does.
        let pending = self.pending(migrations)?;
        let mut newly_applied = Vec::with_capacity(pending.len());
        for (name, sql) in pending {
            self.record(name, sql);
            newly_applied.push(name.to_owned());
        }
        Ok(newly_applied)
    }

    pub(crate) fn applied(&self) -> Vec<String> {
        self.applied.iter().map(|(name, _)| name.clone()).collect()
    }

    pub(crate) fn tables(&self) -> Vec<String> {
        self.tables.iter().cloned().collect()
    }

    /// The migrations not applied yet, once each applied one is seen to be unchanged.
    fn pending<'m>(
        &self,
        migrations: &[(&'m str, &'m str)],
    ) -> Result<Vec<(&'m str, &'m str)>, SqlError> {
        let mut pending = Vec::new();
        for &(name, sql) in migrations {
            match self.applied.iter().find(|(applied, _)| applied == name) {
                Some((_, recorded)) => unchanged(name, recorded, sql)?,
                None => pending.push((name, sql)),
            }
        }
        Ok(pending)
    }

    fn record(&mut self, name: &str, sql: &str) {
        for statement in split_statements(sql) {
            self.shape(name, &statement);
        }
        self.applied.push((name.to_owned(), content_hash(sql)));
        info!(migration = name, "migration recorded in memory");
    }

    /// Follows what `statement` does to the set of tables; every other statement leaves it.
    fn shape(&mut self, migration: &str, statement: &str) {
        if let Some((from, to)) = table_rename(statement) {
            if self.tables.remove(&from) {
                self.tables.insert(to);
            }
            return;
        }
        match recognise_all(statement) {
            Ok(recognised) => recognised.into_iter().for_each(|one| self.follow(one)),
            Err(error) => warn!(
                migration,
                error = %error,
                "a statement was not understood; the tables held in memory do not follow it"
            ),
        }
    }

    fn follow(&mut self, statement: DdlStatement) {
        match statement {
            DdlStatement::CreateTable { table, .. } => {
                self.tables.insert(table);
            }
            DdlStatement::Destructive { verb, object } if verb == "DROP TABLE" => {
                self.tables.remove(&object);
            }
            _ => {}
        }
    }
}

fn unchanged(name: &str, recorded: &str, sql: &str) -> Result<(), SqlError> {
    let found = content_hash(sql);
    if recorded == found {
        debug!(migration = name, "migration already applied; skipping");
        return Ok(());
    }
    Err(SqlError::MigrationChanged {
        name: name.to_owned(),
        applied: recorded.to_owned(),
        found,
    })
}

/// The old and new name of an `ALTER TABLE … RENAME TO …`, which the DDL reader does not name.
fn table_rename(statement: &str) -> Option<(String, String)> {
    let words: Vec<&str> = statement
        .split_whitespace()
        .filter(|word| {
            !["IF", "EXISTS", "ONLY"]
                .iter()
                .any(|skipped| word.eq_ignore_ascii_case(skipped))
        })
        .collect();
    let [alter, table, from, rename, to_word, to] = words.as_slice() else {
        return None;
    };
    let is_rename = [
        (alter, "ALTER"),
        (table, "TABLE"),
        (rename, "RENAME"),
        (to_word, "TO"),
    ]
    .iter()
    .all(|(word, keyword)| word.eq_ignore_ascii_case(keyword));
    is_rename.then(|| (bare(from), bare(to)))
}

/// A table's name as the DDL reader gives it: without its schema, quotes and semicolon.
fn bare(name: &str) -> String {
    let name = name.trim_end_matches(';');
    let name = name.rsplit('.').next().unwrap_or(name);
    name.trim_matches('"').to_owned()
}
