//! Scheduling a job by hand, against the database's own clock.

use chrono::{DateTime, TimeDelta, Utc};
use fundamental_db::IsolationLevel;
use fundamental_jobs::{JobError, JobKind, JobSubject, ScheduleJobs, Scheduled};
use fundamental_sql::{ClusterTime, SqlPool};

/// A job subject named `name`.
pub fn subject(name: &str) -> JobSubject {
    JobSubject::new(name).expect("a subject")
}

/// Schedules a job of `kind` about `subject`, due `due_in` after the database's clock.
pub async fn schedule<K: JobKind>(
    pool: &SqlPool,
    kind: K,
    subject: &JobSubject,
    due_in: TimeDelta,
) {
    let due = database_now(pool).await + due_in;
    schedule_created_at(pool, kind, subject, due).await;
}

/// Schedules a job of `kind` about `subject`, due at `due`, and asserts it was newly created.
pub async fn schedule_created_at<K: JobKind>(
    pool: &SqlPool,
    kind: K,
    subject: &JobSubject,
    due: DateTime<Utc>,
) {
    let outcome = schedule_at(pool, kind, subject, due)
        .await
        .expect("scheduled");
    assert_eq!(outcome, Scheduled::Created);
}

/// Schedules a job of `kind` about `subject`, due at `due`, in a transaction of its own, and
/// returns what scheduling did.
pub async fn schedule_at<K: JobKind>(
    pool: &SqlPool,
    kind: K,
    subject: &JobSubject,
    due: DateTime<Utc>,
) -> Result<Scheduled, JobError> {
    pool.transaction(IsolationLevel::Serializable, async |tx| {
        tx.schedule(kind, subject, due).await
    })
    .await
}

/// The database's own time.
pub async fn database_now(pool: &SqlPool) -> DateTime<Utc> {
    ClusterTime::read(pool)
        .await
        .expect("the cluster clock")
        .to_utc()
}
