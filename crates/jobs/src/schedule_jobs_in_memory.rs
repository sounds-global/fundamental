//! [`ScheduleJobs`] over a [`MemoryTransaction`], so an app proves what it schedules without an
//! engine.
//!
//! The job rows are the ones the SQL transaction writes: one per (kind, subject), so the same
//! pair again leaves one. A memory database has no cluster clock, so the process clock stands in
//! for it where the SQL transaction reads the database's.

use chrono::{DateTime, Utc};
use fundamental_core::model::SqlDb;
use fundamental_db::{
    Filter, KeyedRepositoryTransaction, RepositoryTransaction, RepositoryTransactionQuery,
};
use fundamental_sql_memory::MemoryTransaction;
use tracing::{Span, instrument};

use crate::schedule_jobs::{
    ScheduleJobs, answered, in_range, key, past_the_retention_floor, refuse_repeating,
};
use crate::{
    Cancelled, Held, JobError, JobId, JobKind, JobSubject, Rescheduled, Scheduled, ScheduledJob,
};

impl ScheduleJobs for MemoryTransaction {
    #[instrument(name = "jobs.schedule", skip(self, subject), fields(kind = kind.value(), job_id = %JobId::of(kind, subject), %due, outcome = tracing::field::Empty), err(Debug))]
    async fn schedule<K: JobKind>(
        &mut self,
        kind: K,
        subject: &JobSubject,
        due: DateTime<Utc>,
    ) -> Result<Scheduled, JobError> {
        refuse_repeating(kind)?;
        let due = in_range(kind, due)?;
        past_the_retention_floor(Utc::now(), kind, due)?;
        let job = ScheduledJob::pending(kind.value(), subject.as_str(), due);
        if self
            .insert_if_absent(&job)
            .await
            .map_err(|error| JobError::from(error).about())?
            .is_some()
        {
            return Ok(answered(Scheduled::Created));
        }
        // Nothing else writes inside this transaction, so the row the insert met is still there:
        // a writer outside it is refused at commit.
        let Some(current) =
            KeyedRepositoryTransaction::<ScheduledJob, SqlDb>::find(self, &job.job_id)
                .await
                .map_err(|error| JobError::from(error).about())?
        else {
            return Err(JobError::Contended {
                kind: kind.value().to_owned(),
            });
        };
        if let Some(fired_at) = current.fired_at {
            return Ok(answered(Scheduled::AlreadyFired { fired_at }));
        }
        if current.due_at == due {
            return Ok(answered(Scheduled::Unchanged));
        }
        let from = current.due_at;
        move_to(self, current, due).await?;
        Ok(answered(Scheduled::Moved { from }))
    }

    #[instrument(name = "jobs.reschedule", skip(self, subject), fields(kind = kind.value(), job_id = %JobId::of(kind, subject), %due, outcome = tracing::field::Empty), err(Debug))]
    async fn reschedule<K: JobKind>(
        &mut self,
        kind: K,
        subject: &JobSubject,
        due: DateTime<Utc>,
    ) -> Result<Rescheduled, JobError> {
        refuse_repeating(kind)?;
        let due = in_range(kind, due)?;
        past_the_retention_floor(Utc::now(), kind, due)?;
        let found = KeyedRepositoryTransaction::<ScheduledJob, SqlDb>::find(
            self,
            &JobId::of(kind, subject).as_uuid(),
        )
        .await
        .map_err(|error| JobError::from(error).about())?;
        let outcome = match found {
            Some(job) if job.fired_at.is_none() => {
                move_to(self, job, due).await?;
                Rescheduled::Moved
            }
            _ => Rescheduled::NotPending,
        };
        Span::current().record("outcome", format!("{outcome:?}"));
        Ok(outcome)
    }

    #[instrument(name = "jobs.cancel", skip(self, subject), fields(kind = kind.value(), job_id = %JobId::of(kind, subject), outcome = tracing::field::Empty), err(Debug))]
    async fn cancel<K: JobKind>(
        &mut self,
        kind: K,
        subject: &JobSubject,
    ) -> Result<Cancelled, JobError> {
        refuse_repeating(kind)?;
        let pending = key(JobId::of(kind, subject)).filter(Filter::is_null(ScheduledJob::FIRED_AT));
        let removed = self
            .delete_where(&pending)
            .await
            .map_err(|error| JobError::from(error).about())?;
        let outcome = if removed == 1 {
            Cancelled::Removed
        } else {
            Cancelled::NotPending
        };
        Span::current().record("outcome", format!("{outcome:?}"));
        Ok(outcome)
    }

    #[instrument(name = "jobs.hold", skip(self, subject), fields(kind = kind.value(), job_id = %JobId::of(kind, subject), outcome = tracing::field::Empty), err(Debug))]
    async fn hold<K: JobKind>(&mut self, kind: K, subject: &JobSubject) -> Result<Held, JobError> {
        // A memory transaction takes no row locks: a writer outside it is refused at commit.
        let pending = key(JobId::of(kind, subject)).filter(Filter::is_null(ScheduledJob::FIRED_AT));
        let held = self
            .query_where(&pending)
            .await
            .map_err(|error| JobError::from(error).about())?;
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

/// Writes `job` back due at `due`, with its attempts and last error reset as a move does.
///
/// A memory transaction refuses `update_where`, so the row is read and written whole.
async fn move_to(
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
        .map_err(|error| JobError::from(error).about())
}
