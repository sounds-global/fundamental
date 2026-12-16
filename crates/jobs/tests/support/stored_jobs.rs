//! Reading the job table: one job by its kind and subject, and how many there are.

use fundamental_db::{KeyedRepository, RepositoryAggregate};
use fundamental_jobs::{JobId, JobKind, JobSubject, ScheduledJob};
use fundamental_sql::SqlPool;

/// The stored job of `kind` about `subject`, if there is one.
pub async fn job<K: JobKind>(
    pool: &SqlPool,
    kind: K,
    subject: &JobSubject,
) -> Option<ScheduledJob> {
    pool.repository::<ScheduledJob>()
        .find(&JobId::of(kind, subject).as_uuid())
        .await
        .expect("read the job")
}

/// How many jobs the job table holds.
pub async fn count_jobs(pool: &SqlPool) -> u64 {
    RepositoryAggregate::count(&pool.repository::<ScheduledJob>())
        .await
        .expect("count the jobs")
}
