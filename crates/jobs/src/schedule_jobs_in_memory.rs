//! [`ScheduleJobs`] over a [`MemoryTransaction`], so an app proves what it schedules without an
//! engine.
//!
//! The job rows are the ones the SQL transaction writes: one per (kind, subject), so the same
//! pair again leaves one. A memory database has no cluster clock, so the process clock stands in
//! for it where the SQL transaction reads the database's, and it takes no row locks: a writer
//! outside the transaction is refused at its commit.

use chrono::{DateTime, Utc};
use fundamental_core::model::SqlDb;
use fundamental_db::{
    KeyedRepositoryTransaction, RepositoryTransaction, RepositoryTransactionQuery,
};
use fundamental_sql_memory::MemoryTransaction;
use tracing::{Span, field::Empty, instrument};

use crate::schedule_jobs::{
    ScheduleJobs, answered, from_the_store, in_range, past_the_retention_floor, pending,
    refuse_repeating,
};
use crate::{
    Cancelled, Held, JobError, JobId, JobKind, JobSubject, Rescheduled, Scheduled, ScheduledJob,
};

impl ScheduleJobs for MemoryTransaction {
    #[instrument(name = "jobs.schedule", skip(self, subject), fields(kind = kind.value(), job_id = %JobId::of(kind, subject), %due, outcome = Empty), err(Debug))]
    async fn schedule<K: JobKind>(
        &mut self,
        kind: K,
        subject: &JobSubject,
        due: DateTime<Utc>,
    ) -> Result<Scheduled, JobError> {
        let due = checked_due(kind, due)?;
        // Nothing else writes inside this transaction, so what this read finds stays true until
        // the commit, which refuses a writer outside it.
        let Some(current) = stored(self, JobId::of(kind, subject)).await? else {
            let job = ScheduledJob::pending(kind.value(), subject.as_str(), due);
            RepositoryTransaction::<ScheduledJob, SqlDb>::insert(self, &job)
                .await
                .map_err(from_the_store)?;
            return Ok(answered(Scheduled::Created));
        };
        if let Some(fired_at) = current.fired_at {
            return Ok(answered(Scheduled::AlreadyFired { fired_at }));
        }
        if current.due_at == due {
            return Ok(answered(Scheduled::Unchanged));
        }
        let from = current.due_at;
        due_afresh(self, current, due).await?;
        Ok(answered(Scheduled::Moved { from }))
    }

    #[instrument(name = "jobs.reschedule", skip(self, subject), fields(kind = kind.value(), job_id = %JobId::of(kind, subject), %due, outcome = Empty), err(Debug))]
    async fn reschedule<K: JobKind>(
        &mut self,
        kind: K,
        subject: &JobSubject,
        due: DateTime<Utc>,
    ) -> Result<Rescheduled, JobError> {
        let due = checked_due(kind, due)?;
        let outcome = match stored(self, JobId::of(kind, subject)).await? {
            Some(job) if job.fired_at.is_none() => {
                due_afresh(self, job, due).await?;
                Rescheduled::Moved
            }
            _ => Rescheduled::NotPending,
        };
        Span::current().record("outcome", format!("{outcome:?}"));
        Ok(outcome)
    }

    #[instrument(name = "jobs.cancel", skip(self, subject), fields(kind = kind.value(), job_id = %JobId::of(kind, subject), outcome = Empty), err(Debug))]
    async fn cancel<K: JobKind>(
        &mut self,
        kind: K,
        subject: &JobSubject,
    ) -> Result<Cancelled, JobError> {
        refuse_repeating(kind)?;
        let removed = self
            .delete_where(&pending(JobId::of(kind, subject)))
            .await
            .map_err(from_the_store)?;
        let outcome = if removed == 1 {
            Cancelled::Removed
        } else {
            Cancelled::NotPending
        };
        Span::current().record("outcome", format!("{outcome:?}"));
        Ok(outcome)
    }

    #[instrument(name = "jobs.hold", skip(self, subject), fields(kind = kind.value(), job_id = %JobId::of(kind, subject), outcome = Empty), err(Debug))]
    async fn hold<K: JobKind>(&mut self, kind: K, subject: &JobSubject) -> Result<Held, JobError> {
        let held = self
            .query_where(&pending(JobId::of(kind, subject)))
            .await
            .map_err(from_the_store)?;
        let at = Utc::now();
        let outcome = match held.first() {
            Some(job) if job.due_at > at => Held::Pending {
                due_at: job.due_at,
                at,
            },
            Some(job) => Held::Due {
                due_at: job.due_at,
                at,
            },
            None => Held::NotPending { at },
        };
        Span::current().record("outcome", format!("{outcome:?}"));
        Ok(outcome)
    }
}

/// `due` as a job of `kind` may take it, checked as the SQL transaction checks it but by the
/// process clock: a repeating kind refused, then a time outside the supported years or older
/// than the retention window.
fn checked_due<K: JobKind>(kind: K, due: DateTime<Utc>) -> Result<DateTime<Utc>, JobError> {
    refuse_repeating(kind)?;
    let due = in_range(kind, due)?;
    past_the_retention_floor(Utc::now(), kind, due)?;
    Ok(due)
}

/// The stored job `job_id`, fired or not.
async fn stored(
    tx: &mut MemoryTransaction,
    job_id: JobId,
) -> Result<Option<ScheduledJob>, JobError> {
    KeyedRepositoryTransaction::<ScheduledJob, SqlDb>::find(tx, &job_id.as_uuid())
        .await
        .map_err(from_the_store)
}

/// Writes `job` back due at `due` and attempted from scratch, as the SQL transaction's move does.
///
/// A memory transaction refuses `update_where`, so the row is written whole.
#[instrument(name = "jobs.due_afresh", skip(tx, job), fields(job_id = %job.job_id, %due), err(Debug))]
async fn due_afresh(
    tx: &mut MemoryTransaction,
    job: ScheduledJob,
    due: DateTime<Utc>,
) -> Result<(), JobError> {
    let moved = ScheduledJob {
        due_at: due,
        next_attempt_at: due,
        attempts: 0,
        last_error: None,
        ..job
    };
    RepositoryTransaction::<ScheduledJob, SqlDb>::update(tx, &moved)
        .await
        .map(drop)
        .map_err(from_the_store)
}

#[cfg(test)]
mod tests {
    use chrono::{SubsecRound as _, TimeDelta};
    use fundamental_db::IsolationLevel;
    use fundamental_macros::Variant;
    use fundamental_sql::Repositories as _;
    use fundamental_sql_memory::MemoryDatabase;

    use super::*;

    #[derive(Clone, Copy, Debug, PartialEq, Eq, Variant)]
    enum Deadline {
        #[variant(value = "hold.lapse")]
        HoldLapse,
    }

    impl JobKind for Deadline {}

    fn hold_one() -> JobSubject {
        JobSubject::new("hold/1").expect("a subject")
    }

    /// A database holding the job of `hold/1`, due an hour ago and fired at `fired_at`.
    async fn fired(fired_at: DateTime<Utc>) -> MemoryDatabase {
        let db = MemoryDatabase::new();
        let job = ScheduledJob {
            fired_at: Some(fired_at),
            ..ScheduledJob::pending("hold.lapse", "hold/1", fired_at - TimeDelta::hours(1))
        };
        db.transaction(IsolationLevel::Serializable, async |tx| {
            RepositoryTransaction::<ScheduledJob, SqlDb>::insert(tx, &job).await
        })
        .await
        .expect("the fired job is stored");
        db
    }

    #[tokio::test]
    async fn a_fired_job_is_never_armed_again() {
        let fired_at = Utc::now().trunc_subsecs(6);
        let db = fired(fired_at).await;
        let subject = hold_one();

        let outcome = db
            .transaction(IsolationLevel::Serializable, async |tx| {
                tx.schedule(
                    Deadline::HoldLapse,
                    &subject,
                    Utc::now() + TimeDelta::days(2),
                )
                .await
            })
            .await;

        assert_eq!(
            outcome.expect("answered"),
            Scheduled::AlreadyFired { fired_at }
        );
    }

    #[tokio::test]
    async fn a_fired_job_is_neither_moved_nor_cancelled_nor_held() {
        let db = fired(Utc::now()).await;
        let subject = hold_one();

        let (moved, cancelled, held) = db
            .transaction(IsolationLevel::Serializable, async |tx| {
                let moved = tx
                    .reschedule(
                        Deadline::HoldLapse,
                        &subject,
                        Utc::now() + TimeDelta::days(2),
                    )
                    .await?;
                let cancelled = tx.cancel(Deadline::HoldLapse, &subject).await?;
                let held = tx.hold(Deadline::HoldLapse, &subject).await?;
                Ok::<_, JobError>((moved, cancelled, held))
            })
            .await
            .expect("answered");

        assert_eq!(moved, Rescheduled::NotPending);
        assert_eq!(cancelled, Cancelled::NotPending);
        assert!(matches!(held, Held::NotPending { .. }));
    }
}
