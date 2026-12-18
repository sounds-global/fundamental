use std::fmt::{self, Formatter};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use chrono::{DateTime, SubsecRound, Utc};
use fundamental_core::model::SqlDb;
use fundamental_core::{AnyError, Error as _};
use fundamental_db::{
    DatabaseError, Filter, FilterValue, IsolationLevel, KeyedRepositoryTransaction, Relay,
    RepositoryTransaction, RepositoryTransactionQuery, RetryPolicy, drain_pending,
};
use fundamental_macros::Error;
use fundamental_sql::{ClusterTime, SqlPool, SqlTransaction};
use tracing::field::{Empty, display};
use tracing::{Span, info, instrument, warn};

use crate::arm_repeating::{RepeatingKind, arm_repeating};
use crate::schedule_jobs::{due_assignments, key};
use crate::served_sets::ServedSets;
use crate::{
    FireOutcome, JobBucket, JobError, JobId, JobMounts, JobRelay, JobScope, JobSubject,
    JobsSettings, MountedJobs, ScheduledJob,
};

/// The jobs an application can fire by hand, one at a time, outside its jobs surface.
///
/// `fun run jobs:<name>` reaches it through a [`JobsContext`](crate::JobsContext). A job fired
/// by hand is made due now, then claimed and fired through the claim and the fire the surface's
/// drain uses, so its isolation, its fired mark, its retries, its recorded failure and its
/// `jobs.fire` span are those of a job that fell due.
///
/// Build it from the jobs an application mounts, or from the drain it already has with
/// [`JobsDrain::by_hand`](crate::JobsDrain::by_hand):
///
/// ```no_run
/// use fundamental_core::AnyError;
/// use fundamental_jobs::{
///     Fire, FireOutcome, FiringJob, JobContext, JobError, JobMounts, JobsSettings, ManualJobs,
/// };
/// use fundamental_macros::{job, mount_jobs};
/// use fundamental_sql::SqlPool;
///
/// struct App;
///
/// #[job]
/// async fn lapse_hold(
///     _ctx: JobContext<'_, App>,
///     _job: &FiringJob<LapseHold>,
/// ) -> Result<Fire, AnyError> {
///     Ok(Fire::Done)
/// }
///
/// mount_jobs! { LapseHold }
///
/// # async fn fire(pool: SqlPool) -> Result<Option<FireOutcome>, JobError> {
/// let jobs = ManualJobs::mounting(pool, register_jobs(JobMounts::new(App)), JobsSettings::default())?;
/// match jobs.fire("lapse_hold", Some("hold/1")).await {
///     Ok(outcome) => Ok(Some(outcome)),
///     // The job refused: it stays pending with its failure recorded, for the surface to retry.
///     Err(JobError::HandlerFailed { .. }) => Ok(None),
///     Err(error) => Err(error),
/// }
/// # }
/// ```
pub struct ManualJobs {
    pool: SqlPool,
    relay: JobRelay<MountedJobs, MountedJobs>,
    scope: JobScope,
    settings: JobsSettings,
    repeating: Vec<RepeatingKind>,
}

impl ManualJobs {
    /// The `#[job]` functions in `mounts`, to fire by hand under `settings`.
    ///
    /// # Errors
    ///
    /// [`JobError::InvalidKinds`] when `mounts` is empty, or a mounted job's name is malformed
    /// or mounted twice; [`JobError::InvalidSettings`] with every problem in `settings`.
    #[instrument(name = "jobs.mount", skip_all, fields(jobs = ?mounts.names()))]
    pub fn mounting<S>(
        pool: SqlPool,
        mounts: JobMounts<S>,
        settings: JobsSettings,
    ) -> Result<Self, JobError> {
        Ok(Self::serving(
            pool,
            ServedSets::of_mounts(mounts)?,
            settings.checked()?,
        ))
    }

    /// The jobs of `sets`, to fire by hand under `settings`, which the caller has checked.
    pub(crate) fn serving(pool: SqlPool, sets: ServedSets, settings: JobsSettings) -> Self {
        let repeating = sets.repeating();
        let (scope, sets) = sets.into_scope_and_sets();
        Self {
            repeating,
            relay: JobRelay::serving(pool.clone(), sets, settings.defer()),
            pool,
            scope,
            settings,
        }
    }

    /// The name of every job that can be fired, in mounting order.
    #[must_use]
    pub fn names(&self) -> &[&'static str] {
        self.scope.kinds()
    }

    /// Fires the job `name` about `subject` once, now, and answers what the attempt found.
    ///
    /// A job that is not pending is created due now; a pending one is pulled forward to now. A
    /// job that already fired for `subject` answers [`FireOutcome::AlreadyFired`] and does not
    /// fire again. A job that fails stays pending with its failure recorded, as it does on the
    /// surface, and a running surface retries it after its backoff.
    ///
    /// A repeating job is fired with no subject, about its reserved one. A run that answers done
    /// answers [`FireOutcome::Repeated`] and leaves the job due at the next occurrence after the
    /// fire, so the schedule is intact.
    ///
    /// # Errors
    ///
    /// Each is a [`JobError`]: [`JobError::NotMounted`] for a name that is not mounted, naming
    /// the ones that are; [`JobError::SubjectRequired`] without a subject for a one-shot job;
    /// [`JobError::RepeatingSubject`] with a subject for a repeating one, before any write;
    /// [`JobError::InvalidSubject`] for one that is not a job subject;
    /// [`JobError::ClaimFailed`] when the claim itself failed and [`JobError::NotClaimed`] when
    /// it took nothing; and whatever [`JobRelay::fire`] answers, [`JobError::HandlerFailed`]
    /// with the job's own error code among them.
    #[instrument(
        name = "jobs.fire_by_hand",
        skip(self, subject),
        fields(job_id = Empty, armed = Empty, outcome = Empty)
    )]
    pub async fn fire(&self, name: &str, subject: Option<&str>) -> Result<FireOutcome, JobError> {
        let Some(kind) = self.names().iter().copied().find(|kind| *kind == name) else {
            return Err(JobError::NotMounted {
                name: name.to_owned(),
                mounted: self.names().join(", "),
            });
        };
        let repeating = self.repeating.iter().find(|job| job.kind == kind);
        let subject = JobSubject::new(subject_of(kind, repeating.is_some(), subject)?)?;
        if let Some(&job) = repeating {
            // Makes the row exist, pending and on its grid, so it is only pulled forward below.
            // Boxed: its futures would otherwise deepen this one past the compiler's layout limit.
            Box::pin(arm_repeating(&self.pool, &[job])).await?;
        }
        let job_id = JobId::of_names(kind, subject.as_str());
        let span = Span::current();
        span.record("job_id", display(job_id));

        let subject = &subject;
        let armed = self
            .pool
            .transaction(IsolationLevel::Serializable, async |tx| {
                arm(tx, kind, subject).await
            })
            .await
            .map_err(JobError::about)?;
        span.record("armed", armed.as_str());
        info!(armed = armed.as_str(), "job made due to fire by hand");
        if armed == Armed::AlreadyFired {
            span.record("outcome", FireOutcome::AlreadyFired.as_str());
            return Ok(FireOutcome::AlreadyFired);
        }

        let now = self.database_now().await?;
        let scope = self
            .scope
            .in_bucket(JobBucket::of_name(subject.as_str()))
            .only(job_id);
        let answering = Answering {
            relay: &self.relay,
            answer: Mutex::new(None),
        };
        drain_pending(&self.pool, &answering, &scope, 1, self.retry_policy(), now)
            .await
            .map_err(|cause| JobError::ClaimFailed {
                name: kind.to_owned(),
                cause,
            })?;
        let Some(answer) = answering.answered() else {
            warn!("the job was due but this claim took no row");
            return Err(JobError::NotClaimed {
                name: kind.to_owned(),
            });
        };
        let outcome = answer?;
        span.record("outcome", outcome.as_str());
        Ok(outcome)
    }

    /// The settings' lease and backoff with the defer cadence: the policy the drain claims under.
    fn retry_policy(&self) -> RetryPolicy {
        self.settings
            .retry_policy()
            .with_recurrence(self.settings.defer())
    }

    #[instrument(name = "jobs.database_now", skip_all)]
    async fn database_now(&self) -> Result<DateTime<Utc>, JobError> {
        Ok(ClusterTime::read(&self.pool)
            .await
            .map_err(|cause| JobError::ClockUnavailable { cause })?
            .to_utc())
    }
}

impl fmt::Debug for ManualJobs {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        f.debug_struct("ManualJobs")
            .field("jobs", &self.names())
            .finish_non_exhaustive()
    }
}

/// What making a job due now found.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Armed {
    /// No such job was stored: it was created due now.
    Created,
    /// A pending job was made claimable now.
    PulledForward,
    /// The job already fired for this subject; it is never armed again.
    AlreadyFired,
}

impl Armed {
    fn as_str(self) -> &'static str {
        match self {
            Self::Created => "created",
            Self::PulledForward => "pulled_forward",
            Self::AlreadyFired => "already_fired",
        }
    }
}

/// The subject `kind` is fired about: the one given for a one-shot job, the kind's own stored name
/// for a repeating job, which takes none.
fn subject_of<'a>(
    kind: &'static str,
    repeating: bool,
    given: Option<&'a str>,
) -> Result<&'a str, JobError> {
    match (repeating, given) {
        (true, None) => Ok(kind),
        (true, Some(_)) => Err(JobError::RepeatingSubject {
            name: kind.to_owned(),
        }),
        (false, Some(subject)) => Ok(subject),
        (false, None) => Err(JobError::SubjectRequired {
            name: kind.to_owned(),
        }),
    }
}

/// Makes the job of `kind` about `subject` claimable now by the database's clock.
///
/// A job due later is moved to now and attempted from scratch; an overdue one keeps its due
/// time and its recorded attempts, and only stops waiting for its backoff or its lease.
#[instrument(name = "jobs.arm", skip(tx, subject), fields(subject = subject.as_str()))]
async fn arm(
    tx: &mut SqlTransaction,
    kind: &'static str,
    subject: &JobSubject,
) -> Result<Armed, JobError> {
    let now = ClusterTime::read_in(tx)
        .await
        .map_err(|cause| JobError::ClockUnavailable { cause })?
        .to_utc()
        .trunc_subsecs(6);
    let job = ScheduledJob::pending(kind, subject.as_str(), now);
    if tx.insert_if_absent(&job).await?.is_some() {
        return Ok(Armed::Created);
    }
    let Some(current) =
        KeyedRepositoryTransaction::<ScheduledJob, SqlDb>::find(tx, &job.job_id).await?
    else {
        return Err(JobError::Contended {
            kind: kind.to_owned(),
        });
    };
    if current.fired_at.is_some() {
        return Ok(Armed::AlreadyFired);
    }
    let pending = key(job.job_id()).filter(Filter::is_null(ScheduledJob::FIRED_AT));
    let assignments: Vec<(String, FilterValue)> = if current.due_at > now {
        due_assignments(now).into()
    } else {
        vec![(ScheduledJob::NEXT_ATTEMPT_AT.to_owned(), now.into())]
    };
    tx.update_where(&pending, &assignments).await?;
    Ok(Armed::PulledForward)
}

/// The relay one firing by hand drains through: fires the job as the surface does and keeps
/// what it answered.
struct Answering<'a> {
    relay: &'a JobRelay<MountedJobs, MountedJobs>,
    answer: Mutex<Option<Result<FireOutcome, Arc<JobError>>>>,
}

impl Answering<'_> {
    /// What the fire answered, or `None` when the claim took no row.
    ///
    /// Called once the drain is done, so the drain's share of a failure has been dropped and the
    /// [`JobError`] is the caller's alone.
    fn answered(self) -> Option<Result<FireOutcome, JobError>> {
        let answer = self
            .answer
            .into_inner()
            .unwrap_or_else(PoisonError::into_inner)?;
        Some(answer.map_err(|shared| {
            Arc::try_unwrap(shared).unwrap_or_else(|still_shared| {
                warn!(
                    code = %still_shared.error_code(),
                    "the drain still holds the job's failure; it is returned as a store error"
                );
                JobError::Store(DatabaseError::Other(AnyError::new(Relayed::Failed(
                    still_shared,
                ))))
            })
        }))
    }
}

impl Relay<ScheduledJob> for Answering<'_> {
    /// Keeps what the job answered for the caller, and hands the drain the same failure to
    /// record on the row.
    async fn relay(&self, row: &ScheduledJob) -> Result<(), AnyError> {
        let answer = self.relay.fire(row).await.map_err(Arc::new);
        let relayed = match &answer {
            Ok(_) => Ok(()),
            Err(error) => Err(AnyError::new(Relayed::Failed(Arc::clone(error)))),
        };
        *self.answer.lock().unwrap_or_else(PoisonError::into_inner) = Some(answer);
        relayed
    }

    fn retry_cap(&self, row: &ScheduledJob) -> Option<Duration> {
        self.relay.cap_for(row)
    }
}

/// A job's failure as the drain records it on the row: the very [`JobError`] returned to the
/// caller, shared, so its code, message, status, retryable flag, exit code and cause all
/// come through.
#[derive(Debug, Error)]
enum Relayed {
    /// The job's own failure.
    #[error(transparent)]
    Failed(Arc<JobError>),
}

#[cfg(test)]
mod tests {
    use std::error::Error as _;

    use fundamental_sql::SqlConfig;
    use tracing_test::traced_test;

    use super::*;

    #[test]
    fn the_drain_records_a_failure_as_the_job_error_returned_to_the_caller() {
        let error = Arc::new(JobError::Contended {
            kind: "lapse_hold".to_owned(),
        });

        let relayed = AnyError::new(Relayed::Failed(Arc::clone(&error)));

        let recorded = relayed.get();
        assert_eq!(
            (
                recorded.error_code(),
                recorded.http_status_code(),
                recorded.is_retryable(),
                recorded.exit_code(),
                relayed.to_string(),
            ),
            ("JOBS_012", 409, true, error.exit_code(), error.to_string(),)
        );
    }

    #[test]
    fn the_drain_records_a_handler_failure_with_its_cause() {
        let cause = AnyError::new(JobError::NotClaimed {
            name: "lapse_hold".to_owned(),
        });
        let error = JobError::HandlerFailed {
            kind: "lapse_hold".to_owned(),
            handler_code: "JOBS_019".to_owned(),
            cause: cause.clone(),
        };

        let relayed = AnyError::new(Relayed::Failed(Arc::new(error)));

        let chained = relayed
            .source()
            .and_then(|job_error| job_error.source())
            .map(ToString::to_string);
        assert_eq!(chained, Some(cause.to_string()));
    }

    #[tokio::test]
    #[traced_test]
    async fn a_refused_mount_is_not_logged() {
        let pool = SqlPool::connect_lazy(&SqlConfig::development(
            "postgresql://jobs@127.0.0.1:1/jobs",
        ))
        .expect("a lazy pool");

        let _refused = ManualJobs::mounting(pool, JobMounts::new(()), JobsSettings::default())
            .expect_err("no job mounted is refused");

        assert!(!logs_contain("ERROR"));
    }
}
