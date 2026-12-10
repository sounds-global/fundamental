//! A drain over [`Deadline`] jobs with settings short enough for a test, and draining it dry.

use std::sync::Arc;

use fundamental_jobs::{JobHandler, JobsDrain, JobsSettings};
use fundamental_runtime::OutboxDrain;
use fundamental_sql::SqlPool;

use super::Deadline;

/// One-second leases and backoffs, so a lapsed lease or a retry fits inside a test.
pub fn quick() -> JobsSettings {
    JobsSettings {
        lease_secs: 1,
        backoff_base_secs: 1,
        backoff_max_secs: 1,
        concurrency: 4,
        ..JobsSettings::default()
    }
}

/// A drain of the [`Deadline`] jobs on `pool` that fires them with `handler`, on [`quick`]
/// settings.
pub fn drain<H: JobHandler<Deadline>>(pool: &SqlPool, handler: Arc<H>) -> JobsDrain<Deadline, H> {
    JobsDrain::new(pool.clone(), handler, quick()).expect("a drain")
}

/// Drains until a tick claims nothing.
pub async fn drain_until_idle(drain: &dyn OutboxDrain) {
    for _ in 0..50 {
        let report = drain.drain(100).await.expect("a drain tick");
        if report.claimed == 0 {
            return;
        }
    }
    panic!("the table never went idle");
}
