//! Arming the repeating jobs a drain serves: making sure each has one row, due in time.

use chrono::{DateTime, Utc};
use fundamental_core::model::SqlDb;
use fundamental_db::{
    Filter, FilterValue, IsolationLevel, KeyedRepositoryTransaction, RepositoryTransaction,
    RepositoryTransactionQuery,
};
use fundamental_sql::{ClusterTime, SqlPool, SqlTransaction};
use tracing::{debug, info, instrument};

use crate::schedule_jobs::{due_assignments, key};
use crate::supported_years::OUTSIDE_SUPPORTED_YEARS;
use crate::{JobError, JobInterval, ScheduledJob};

/// How many times arming one job starts over after another writer changed it under it, before it
/// answers [`JobError::Contended`].
const ARM_ATTEMPTS: usize = 8;

/// A repeating kind a drain serves, with the interval it repeats at.
#[derive(Clone, Copy, Debug)]
pub(crate) struct RepeatingKind {
    /// The kind's stored name, which is also the subject of its one row.
    pub(crate) kind: &'static str,
    /// How often the kind is due.
    pub(crate) interval: JobInterval,
}

/// What arming one repeating job found and did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Armed {
    /// No row was stored: one was created, due at `due`.
    Created { due: DateTime<Utc> },
    /// A pending row was due at `from`, later than the next occurrence: it is now due at `due`.
    PulledEarlier {
        from: DateTime<Utc>,
        due: DateTime<Utc>,
    },
    /// A row carrying the fired mark of `fired_at`, from when the kind was one-shot, is pending
    /// again, due at `due`.
    RearmedFromFired {
        fired_at: DateTime<Utc>,
        due: DateTime<Utc>,
    },
    /// A pending row due at `due`, at or before the next occurrence `next`, was left as it was.
    Left {
        due: DateTime<Utc>,
        next: DateTime<Utc>,
    },
}

/// Arms every job of `repeating`, by the database's clock: the kind's one row, about its own
/// stored name, exists and is due no later than the next occurrence.
///
/// Arming never moves a job later, never cancels, and touches no row of a kind not in
/// `repeating`. Many processes may arm at once: they converge on one row.
///
/// # Errors
///
/// [`JobError::ClockUnavailable`] when the database's clock cannot be read;
/// [`JobError::DueOutOfRange`] when a next occurrence lies outside the years 2000 to 2200;
/// [`JobError::Contended`] when other writers keep changing a job; a store error otherwise.
pub(crate) async fn arm_repeating(
    pool: &SqlPool,
    repeating: &[RepeatingKind],
) -> Result<(), JobError> {
    for &job in repeating {
        let armed = arm_kind(pool, job).await?;
        report(job, armed);
    }
    Ok(())
}

/// Arms the job `kind` in a transaction of its own, starting over when a concurrent writer won.
#[instrument(
    name = "jobs.arm_repeating.kind",
    skip(pool),
    fields(kind = job.kind, interval_secs = job.interval.as_secs()),
    err(Debug)
)]
async fn arm_kind(pool: &SqlPool, job: RepeatingKind) -> Result<Armed, JobError> {
    let kind = job.kind;
    let mut attempt = 1;
    loop {
        let armed = pool
            .transaction(IsolationLevel::Serializable, async |tx| {
                arm_in(tx, job).await
            })
            .await
            .map_err(JobError::about);
        match armed {
            Err(JobError::Contended { .. }) if attempt < ARM_ATTEMPTS => {
                debug!(kind, attempt, "job changed while arming; arming again");
                attempt += 1;
            }
            other => return other,
        }
    }
}

/// Arms `kind` inside `tx`.
#[instrument(
    name = "jobs.arm_repeating.in",
    skip(tx),
    fields(kind = job.kind, interval_secs = job.interval.as_secs())
)]
async fn arm_in(tx: &mut SqlTransaction, job: RepeatingKind) -> Result<Armed, JobError> {
    let RepeatingKind { kind, interval } = job;
    let now = ClusterTime::read_in(tx)
        .await
        .map_err(|cause| JobError::ClockUnavailable { cause })?
        .to_utc();
    let next = interval
        .next_occurrence(now)
        .map_err(|_| JobError::DueOutOfRange {
            kind: kind.to_owned(),
            due: now.to_rfc3339(),
            reason: OUTSIDE_SUPPORTED_YEARS,
        })?;
    // The reserved subject is the kind's own stored name: always a legal subject.
    let job = ScheduledJob::pending(kind, kind, next);
    if tx.insert_if_absent(&job).await?.is_some() {
        return Ok(Armed::Created { due: next });
    }
    let Some(current) =
        KeyedRepositoryTransaction::<ScheduledJob, SqlDb>::find(tx, &job.job_id).await?
    else {
        return Err(JobError::Contended {
            kind: kind.to_owned(),
        });
    };
    if let Some(fired_at) = current.fired_at {
        let mut assignments = due_assignments(next).to_vec();
        assignments.push((ScheduledJob::FIRED_AT.to_owned(), FilterValue::Null));
        let fired = key(job.job_id()).filter(Filter::is_not_null(ScheduledJob::FIRED_AT));
        tx.update_where(&fired, &assignments).await?;
        return Ok(Armed::RearmedFromFired {
            fired_at,
            due: next,
        });
    }
    if current.due_at <= next {
        return Ok(Armed::Left {
            due: current.due_at,
            next,
        });
    }
    // Fenced to a pending row due later than `next`, so arming can only move a job earlier.
    let later = key(job.job_id())
        .filter(Filter::is_null(ScheduledJob::FIRED_AT))
        .filter(Filter::gt(ScheduledJob::DUE_AT, next));
    tx.update_where(&later, &due_assignments(next)).await?;
    Ok(Armed::PulledEarlier {
        from: current.due_at,
        due: next,
    })
}

/// Logs what arming `kind` did: a change at info, a row left as it was at debug.
#[expect(
    clippy::cognitive_complexity,
    reason = "each tracing macro expands to level-check branches the lint counts; the match is four plain log calls"
)]
fn report(job: RepeatingKind, armed: Armed) {
    let RepeatingKind { kind, interval } = job;
    let secs = interval.as_secs();
    match armed {
        Armed::Created { due } => {
            info!(job = kind, interval_secs = secs, %due, "repeating job created");
        }
        Armed::PulledEarlier { from, due } => {
            info!(job = kind, interval_secs = secs, %from, %due, "repeating job pulled earlier");
        }
        Armed::RearmedFromFired { fired_at, due } => {
            info!(
                job = kind,
                interval_secs = secs,
                %fired_at,
                %due,
                "repeating job re-armed from a fired record"
            );
        }
        Armed::Left { due, next } => {
            debug!(job = kind, interval_secs = secs, %due, %next, "repeating job left as it was");
        }
    }
}
