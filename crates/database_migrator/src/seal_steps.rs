//! What a YCQL keyspace's tables encrypt, held to the record the migrator keeps of it:
//! planned, guarded and recorded around [`MigrateRunner::apply_cql`], and compared by
//! [`MigrateRunner::check_cql`].

use fundamental_cql::CqlPool;
use fundamental_cql::migration::{CqlIntrospector, SealRecords};
use fundamental_db::migration::{MigrationResult, SchemaIntrospector as _, SealStep};
use tracing::{info, instrument};

use crate::MigrateRunner;
use crate::resolve::from_cql;

impl MigrateRunner {
    /// The step each registered YCQL model's table takes from the record `pool`'s keyspace
    /// keeps of it to what the model declares now, against the keyspace as it is.
    ///
    /// # Errors
    ///
    /// [`SealRefusal`](fundamental_db::migration::SealRefusal), through
    /// [`MigrationError::Seal`](fundamental_db::migration::MigrationError::Seal), for a model
    /// that changes whether a stored column is encrypted in one step, or what its table's
    /// ciphertexts are sealed to with no rebinding; otherwise the store's error.
    #[instrument(skip(self, pool), err(Debug))]
    pub(crate) async fn seal_steps(&self, pool: &CqlPool) -> MigrationResult<Vec<SealStep>> {
        let records = SealRecords::read(pool).await.map_err(from_cql)?;
        let live = CqlIntrospector::introspect(pool).await?;
        let mut steps = Vec::new();
        for table in self.cql_tables() {
            let recorded = records.get(&table.name);
            steps.push(SealStep::plan(
                recorded,
                &table,
                live.tables.get(&table.name),
            )?);
        }
        Ok(steps)
    }

    /// Counts what each of `steps` guards, and refuses the first that counts a row: a
    /// transition or a rebinding ended while a stored value is in its old form, or a table
    /// adopted with plain text in a column its model declares encrypted.
    ///
    /// # Errors
    ///
    /// The guard's [`SealRefusal`](fundamental_db::migration::SealRefusal); otherwise the
    /// store's error.
    #[instrument(skip_all, err(Debug))]
    pub(crate) async fn guard_seals(pool: &CqlPool, steps: &[SealStep]) -> MigrationResult<()> {
        for step in steps {
            for guard in step.guards() {
                let counted = SealRecords::count(pool, step.table(), guard).await;
                let remaining = counted.map_err(from_cql)?;
                info!(
                    table = step.table(),
                    ?guard,
                    remaining,
                    "counted what a step of a table's encryption guards"
                );
                if remaining > 0 {
                    return Err(guard.refusal(step.table(), remaining).into());
                }
            }
        }
        Ok(())
    }

    /// Records what each of `steps` ends at.
    ///
    /// # Errors
    ///
    /// The store's error, among them a record another migrator changed meanwhile.
    #[instrument(skip_all, err(Debug))]
    pub(crate) async fn keep_seals(pool: &CqlPool, steps: &[SealStep]) -> MigrationResult<()> {
        for step in steps {
            SealRecords::keep(pool, step).await.map_err(from_cql)?;
        }
        Ok(())
    }

    /// The tables whose encryption the models declare otherwise than the keyspace records
    /// it, or that have no record yet: what the next `apply_cql` records.
    ///
    /// # Errors
    ///
    /// As [`seal_steps`](Self::seal_steps).
    pub(crate) async fn unrecorded_seals(&self, pool: &CqlPool) -> MigrationResult<Vec<String>> {
        let steps = self.seal_steps(pool).await?;
        let pending = steps.iter().filter(|step| step.is_pending());
        Ok(pending.map(|step| step.table().to_owned()).collect())
    }
}
