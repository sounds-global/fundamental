//! The row a handler writes for each fire, the write itself, and the reads that find those rows.

use chrono::{DateTime, Utc};
use fundamental_core::AnyError;
use fundamental_db::{Filter, QueryBuilder, QueryExecutor, RepositoryTransaction};
use fundamental_jobs::{FiringJob, JobKind};
use fundamental_macros::Model;
use fundamental_sql::{SqlPool, SqlTransaction};
use uuid::Uuid;

/// One committed effect of one fire.
#[derive(Clone, Debug, Model)]
#[model(sql)]
pub struct Effect {
    #[model(id)]
    pub id: Uuid,
    pub kind: String,
    pub subject: String,
    pub due_at: DateTime<Utc>,
    pub fired_at: DateTime<Utc>,
    pub sequence: i64,
}

/// Writes the effect of firing `job` in the fire transaction, numbered `sequence`.
pub async fn record<K: JobKind>(
    tx: &mut SqlTransaction,
    job: &FiringJob<K>,
    sequence: i64,
) -> Result<(), AnyError> {
    let effect = Effect {
        id: Uuid::new_v4(),
        kind: job.kind.value().to_owned(),
        subject: job.subject.as_str().to_owned(),
        due_at: job.due_at,
        fired_at: job.fired_at,
        sequence,
    };
    RepositoryTransaction::insert(tx, &effect)
        .await
        .map_err(AnyError::new)?;
    Ok(())
}

/// Every committed effect, in the order the handler wrote them.
pub async fn effects(pool: &SqlPool) -> Vec<Effect> {
    let mut effects = pool
        .query_executor::<Effect>()
        .execute(&QueryBuilder::new().already_addressed())
        .await
        .expect("read the effects");
    effects.sort_by_key(|effect| effect.sequence);
    effects
}

/// How many committed effects there are about `subject`.
pub async fn effects_for(pool: &SqlPool, subject: &str) -> usize {
    pool.query_executor::<Effect>()
        .execute(
            &QueryBuilder::new()
                .filter(Filter::eq(Effect::SUBJECT, subject))
                .already_addressed(),
        )
        .await
        .expect("read the effects")
        .len()
}
