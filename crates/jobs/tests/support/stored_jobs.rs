//! Reading the job table: one job by its kind and subject, and how many there are.

use fundamental_db::{KeyedRepository, RepositoryAggregate};
use fundamental_jobs::{JobId, JobSubject, ScheduledJob};
use fundamental_sql::SqlPool;

use super::Deadline;

pub async fn job(pool: &SqlPool, kind: Deadline, subject: &JobSubject) -> Option<ScheduledJob> {
    pool.repository::<ScheduledJob>()
        .find(&JobId::of(kind, subject).as_uuid())
        .await
        .expect("read the job")
}

pub async fn count_jobs(pool: &SqlPool) -> u64 {
    RepositoryAggregate::count(&pool.repository::<ScheduledJob>())
        .await
        .expect("count the jobs")
}
