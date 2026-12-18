//! Taking a job's lease by hand, as a worker would, and waiting it out.

use std::time::Duration;

use chrono::{DateTime, TimeDelta, Utc};
use fundamental_core::model::SqlDb;
use fundamental_db::OutboxClaimer;
use fundamental_jobs::{JobBucket, JobKind, JobScope, ScheduledJob};
use fundamental_sql::SqlPool;

use super::subject;

/// Claims the job of kind `K` about `name` as a worker would, leasing it until `lease` past `now`.
pub async fn claim<K: JobKind>(
    pool: &SqlPool,
    name: &str,
    now: DateTime<Utc>,
    lease: TimeDelta,
) -> ScheduledJob {
    let scope = JobScope::of::<K>().in_bucket(JobBucket::of(&subject(name)));
    let claim = OutboxClaimer::<ScheduledJob, SqlDb>::claim(pool, &scope, 10, now, now + lease)
        .await
        .expect("a claim");
    claim
        .rows
        .into_iter()
        .find(|row| row.subject() == name)
        .expect("the job is claimed")
}

/// Waits past a one-second lease by the database's clock.
pub async fn past_the_lease() {
    tokio::time::sleep(Duration::from_millis(1_300)).await;
}
