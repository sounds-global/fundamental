use std::fmt;

use fundamental_sql::SqlTransaction;

/// What a `#[job]` function fires with: the firing transaction and the application's state.
///
/// The transaction is the one that marks the job fired, so whatever the function writes through
/// [`tx`](Self::tx) commits or rolls back with that mark. A test builds one with
/// [`new`](Self::new) and calls the function directly, with no surface running:
///
/// ```no_run
/// use chrono::{TimeDelta, Utc};
/// use fundamental_core::{AnyError, Error as _};
/// use fundamental_db::IsolationLevel;
/// use fundamental_jobs::{Fire, FiringJob, JobContext, JobError, JobSubject};
/// use fundamental_macros::job;
/// use fundamental_sql::SqlPool;
///
/// struct App {
///     grace_days: i64,
/// }
///
/// #[job]
/// async fn lapse_hold(
///     ctx: JobContext<'_, App>,
///     job: &FiringJob<LapseHold>,
/// ) -> Result<Fire, AnyError> {
///     let grace = TimeDelta::days(ctx.state().grace_days);
///     if job.fired_at < job.due_at + grace {
///         return Ok(Fire::NotBefore(job.due_at + grace));
///     }
///     Ok(Fire::Done)
/// }
///
/// # async fn test(pool: SqlPool) -> Result<(), JobError> {
/// let app = App { grace_days: 2 };
/// let due_at = Utc::now();
/// let job = FiringJob {
///     kind: LapseHold,
///     subject: JobSubject::new("hold/1")?,
///     due_at,
///     fired_at: due_at,
///     failed_attempts: 0,
/// };
/// let (app, job) = (&app, &job);
/// let verdict = pool
///     .transaction(IsolationLevel::RepeatableRead, async |tx| {
///         // A transaction answers a Fundamental error, as the surface makes of a failure.
///         lapse_hold(JobContext::new(tx, app), job)
///             .await
///             .map_err(|cause| JobError::HandlerFailed {
///                 kind: "lapse_hold".to_owned(),
///                 handler_code: cause.get().error_code().to_owned(),
///                 cause,
///             })
///     })
///     .await?;
/// assert_eq!(verdict, Fire::NotBefore(due_at + TimeDelta::days(2)));
/// # Ok(())
/// # }
/// ```
pub struct JobContext<'a, S> {
    tx: &'a mut SqlTransaction,
    state: &'a S,
}

impl<'a, S> JobContext<'a, S> {
    /// A context firing within `tx` with `state`.
    #[must_use = "a job function fires only when called with its context"]
    pub fn new(tx: &'a mut SqlTransaction, state: &'a S) -> Self {
        Self { tx, state }
    }

    /// The firing transaction: the job's effect is written through it, and an effect outside the
    /// database leaves through an outbox row written on it.
    pub fn tx(&mut self) -> &mut SqlTransaction {
        self.tx
    }

    /// The application's state.
    #[must_use]
    pub fn state(&self) -> &'a S {
        self.state
    }
}

impl<S> fmt::Debug for JobContext<'_, S> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("JobContext").finish_non_exhaustive()
    }
}
