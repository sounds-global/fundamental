use std::borrow::Cow;
use std::fmt::{self, Formatter};
use std::sync::{Mutex, PoisonError};

use chrono::{DateTime, SubsecRound, Utc};
use fundamental_core::model::SqlDb;
use fundamental_core::{AnyError, Error as _};
use fundamental_db::{
    Filter, FilterValue, IsolationLevel, KeyedRepositoryTransaction, Relay, RepositoryTransaction,
    RepositoryTransactionQuery, RetryPolicy, drain_pending,
};
use fundamental_sql::{ClusterTime, SqlPool, SqlTransaction};
use tracing::field::{Empty, display};
use tracing::{Span, info, instrument, warn};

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
        let (scope, sets) = sets.into_scope_and_sets();
        Self {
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
    /// # Errors
    ///
    /// Each is a [`JobError`]: [`JobError::NotMounted`] for a name that is not mounted, naming
    /// the ones that are; [`JobError::SubjectRequired`] without a subject;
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
        let Some(subject) = subject else {
            return Err(JobError::SubjectRequired {
                name: kind.to_owned(),
            });
        };
        let subject = JobSubject::new(subject)?;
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
    answer: Mutex<Option<Result<FireOutcome, JobError>>>,
}

impl Answering<'_> {
    fn answered(self) -> Option<Result<FireOutcome, JobError>> {
        self.answer
            .into_inner()
            .unwrap_or_else(PoisonError::into_inner)
    }
}

impl Relay<ScheduledJob> for Answering<'_> {
    /// Keeps the [`JobError`] for the caller, and hands the drain its code and message to
    /// record on the row.
    async fn relay(&self, row: &ScheduledJob) -> Result<(), AnyError> {
        let answer = self.relay.fire(row).await;
        let relayed = match &answer {
            Ok(_) => Ok(()),
            Err(error) => Err(AnyError::new(Recorded::of(error))),
        };
        *self.answer.lock().unwrap_or_else(PoisonError::into_inner) = Some(answer);
        relayed
    }
}

/// A job's failure as the drain records it on the row: its code and its message.
#[derive(Debug)]
struct Recorded {
    code: &'static str,
    message: String,
}

impl Recorded {
    fn of(error: &JobError) -> Self {
        Self {
            code: error.error_code(),
            message: error.to_string(),
        }
    }
}

impl fmt::Display for Recorded {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for Recorded {}

impl fundamental_core::Error for Recorded {
    fn error_code(&self) -> &'static str {
        self.code
    }

    fn display_message(&self) -> Cow<'_, str> {
        Cow::Borrowed(&self.message)
    }
}
