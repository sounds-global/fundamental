//! Durable jobs due at a time.
//!
//! A job is declared in one of two styles, and both fire on one [`JobsSurface`]:
//!
//! - as a function with `#[job]`, which emits a marker type implementing [`JobFunction`]; an
//!   application lists its markers in `mount_jobs!` and passes the [`JobMounts`] it registers to
//!   [`JobsSurface::mounting`] or [`JobsSurface::serving_mounted`];
//! - as a variant of an application-wide [`JobKind`] enum, fired by a [`JobHandler`].
//!
//! Either way a job is scheduled, moved and cancelled in the caller's transaction through
//! [`ScheduleJobs`], by its marker or its enum variant.
//!
//! A job is fired once by hand with `fun run jobs:<name> --subject <id>`: an application lists
//! [`jobs_command`] in its `commands_main!`, over a context that implements [`JobsContext`] and
//! holds the [`ManualJobs`] it fires. A repeating job is fired the same way with no `--subject`;
//! it answers [`FireOutcome::Repeated`] and stays on its grid.
//!
//! # Repeating jobs
//!
//! A repeating job fires on a fixed interval and survives restarts and deploys. It is one durable
//! row that the jobs surface arms by itself: the app schedules nothing, migrates nothing and seeds
//! nothing. Declare it where any job is declared, in either style.
//!
//! As a function, with `every` on `#[job]`, listed in `mount_jobs!` like any other job:
//!
//! ```no_run
//! use fundamental_core::AnyError;
//! use fundamental_jobs::{Fire, FiringJob, JobContext, JobMounts, JobsSettings, JobsSurface};
//! use fundamental_macros::{job, mount_jobs};
//! use fundamental_sql::SqlPool;
//!
//! struct App;
//!
//! #[job(every = "1m")]
//! async fn sweep_due(
//!     _ctx: JobContext<'_, App>,
//!     _job: &FiringJob<SweepDue>,
//! ) -> Result<Fire, AnyError> {
//!     Ok(Fire::Done)
//! }
//!
//! mount_jobs! { SweepDue }
//!
//! # fn build(pool: SqlPool) -> Result<(), AnyError> {
//! let surface = JobsSurface::mounting(
//!     "jobs",
//!     pool,
//!     register_jobs(JobMounts::new(App)),
//!     JobsSettings::default(),
//! )
//! .map_err(AnyError::new)?;
//! # drop(surface);
//! # Ok(())
//! # }
//! ```
//!
//! As a variant of a [`JobKind`] enum, with [`JobKind::every`]. One enum may hold one-shot and
//! repeating kinds together:
//!
//! ```no_run
//! use std::sync::Arc;
//! use std::time::Duration;
//!
//! use fundamental_core::AnyError;
//! use fundamental_jobs::{Fire, FiringJob, JobHandler, JobKind, JobsSettings, JobsSurface};
//! use fundamental_macros::Variant;
//! use fundamental_sql::{SqlPool, SqlTransaction};
//!
//! #[derive(Clone, Copy, Debug, PartialEq, Eq, Variant)]
//! enum Work {
//!     #[variant(value = "hold.lapse")]
//!     HoldLapse,
//!     #[variant(value = "sweep.due")]
//!     SweepDue,
//! }
//!
//! impl JobKind for Work {
//!     fn every(&self) -> Option<Duration> {
//!         match self {
//!             Self::HoldLapse => None,
//!             Self::SweepDue => Some(Duration::from_secs(60)),
//!         }
//!     }
//! }
//!
//! struct Handler;
//!
//! impl JobHandler<Work> for Handler {
//!     async fn fire(
//!         &self,
//!         _tx: &mut SqlTransaction,
//!         _job: &FiringJob<Work>,
//!     ) -> Result<Fire, AnyError> {
//!         Ok(Fire::Done)
//!     }
//! }
//!
//! # fn build(pool: SqlPool) -> Result<(), AnyError> {
//! let surface = JobsSurface::<Work, Handler>::new(
//!     "jobs",
//!     pool,
//!     Arc::new(Handler),
//!     JobsSettings::default(),
//! )
//! .map_err(AnyError::new)?;
//! # drop(surface);
//! # Ok(())
//! # }
//! ```
//!
//! ## The interval
//!
//! `every` takes a whole number and one unit: `s`, `m`, `h` or `d`, as in `"30s"`, `"1m"`,
//! `"15m"`, `"1h"` and `"1d"`. Any other spelling does not compile. An interval is a whole number
//! of seconds from one second up to 366 days; on an enum kind, anything else is refused when the
//! surface, the drain or the by-hand firer is built ([`JobError::InvalidKinds`]). The interval
//! comes from the code alone: never read it from configuration, the environment or input, since
//! nothing there may set or change it.
//!
//! ## What is promised
//!
//! - Each occurrence fires once, however many processes serve the job.
//! - Occurrences sit on a grid counted from the Unix epoch in UTC, by the database's clock: a
//!   `"15m"` job is due at :00, :15, :30 and :45, and a `"1d"` job at UTC midnight. There are no
//!   time zones.
//! - Occurrences missed while nothing was draining collapse into one fire: an hour of downtime is
//!   followed by one run, not sixty. A run longer than its interval is followed by the next grid
//!   instant after it finished; runs never overlap.
//! - A failing run is retried with the usual backoff, never later than one interval after it
//!   failed.
//! - The same transaction that commits the job's effect arms the next occurrence. A job may still
//!   run again when its transaction did not commit, so an effect outside the database leaves
//!   through an outbox row written in that transaction.
//!
//! A repeating job fires no more often than the drain polls: `poll_interval_ms` under `[jobs]`
//! ([`JobsSettings::poll_interval_ms`], one second by default). Lower it for a tighter tick.
//!
//! A repeating job never leaves a fired record behind, so the purge never sees it.
//!
//! ## Operating one
//!
//! [`ScheduleJobs`] refuses `schedule`, `reschedule` and `cancel` for a repeating job, by marker or
//! by enum variant, with [`JobError::RepeatingKind`], and writes nothing. `hold` works as for any
//! job. Run one by hand with `fun run jobs:<name>`: no `--subject`, since a subject is refused
//! with [`JobError::RepeatingSubject`]. The run leaves the job on its grid.
//!
//! To retire a repeating job, delete its marker or variant from the code. Nothing cancels the row:
//! it stays pending and unfired, because a surface cannot tell a retired job from one another app,
//! or another version of this app during a rolling deploy, still serves. The surface's start-up
//! report of pending jobs nothing serves names it at every start until the row is removed. Once
//! no deployed version serves the kind, remove its one row, whose subject is the kind's own stored
//! name (here `sweep.due`), and no other:
//!
//! ```sql
//! DELETE FROM fundamental_jobs WHERE kind = 'sweep.due' AND subject = 'sweep.due';
//! ```
//!
//! Run it only after every version that serves the kind is gone: a version still serving it arms
//! the row again.
//!
//! ## Or the periodic task
//!
//! A repeating job is durable: one fire per occurrence across processes, retried on failure, with
//! its effect committed together with its schedule. Use the runtime's `PeriodicSurface` instead
//! for cheap in-process work that every process may run on its own and that needs no retry, as
//! the jobs purge does.

#![forbid(unsafe_code)]
#![warn(missing_docs)]

mod arm_repeating;
mod cancelled;
mod fire;
mod fire_outcome;
mod firing_job;
mod held;
mod job_bucket;
#[cfg(feature = "test-support")]
mod job_confinement;
mod job_context;
mod job_error;
mod job_function;
mod job_function_handler;
mod job_handler;
mod job_id;
mod job_interval;
mod job_kind;
mod job_mounts;
mod job_relay;
mod job_scope;
mod job_subject;
mod jobs_command;
mod jobs_context;
mod jobs_drain;
mod jobs_migrations;
mod jobs_purge;
mod jobs_settings;
mod jobs_surface;
mod kind_set;
mod manual_jobs;
mod mounted_jobs;
mod report_unserved_kinds;
mod rescheduled;
mod schedule_jobs;
#[cfg(feature = "sql-memory")]
mod schedule_jobs_in_memory;
mod scheduled;
mod scheduled_job;
mod served_sets;
mod supported_years;
#[cfg(test)]
mod test_kinds;
#[cfg(test)]
mod test_log;

pub use cancelled::Cancelled;
pub use fire::Fire;
pub use fire_outcome::FireOutcome;
pub use firing_job::FiringJob;
pub use held::Held;
pub use job_bucket::JobBucket;
#[cfg(feature = "test-support")]
pub use job_confinement::JobConfinement;
pub use job_context::JobContext;
pub use job_error::JobError;
pub use job_function::JobFunction;
pub use job_handler::JobHandler;
pub use job_id::JobId;
pub use job_interval::{JobInterval, JobIntervalError, JobOccurrenceError};
pub use job_kind::JobKind;
pub use job_mounts::JobMounts;
pub use job_relay::JobRelay;
pub use job_scope::JobScope;
pub use job_subject::JobSubject;
pub use jobs_command::jobs_command;
pub use jobs_context::JobsContext;
pub use jobs_drain::{JobsDrain, MountedJobsDrain};
pub use jobs_migrations::JOBS_MIGRATIONS;
pub use jobs_purge::JobsPurge;
pub use jobs_settings::JobsSettings;
pub use jobs_surface::{JobsSurface, MountedJobsSurface};
pub use manual_jobs::ManualJobs;
pub use mounted_jobs::MountedJobs;
pub use rescheduled::Rescheduled;
pub use schedule_jobs::ScheduleJobs;
pub use scheduled::Scheduled;
pub use scheduled_job::ScheduledJob;

/// What `#[job]` and `mount_jobs!` name in the code they generate. Not part of the public API.
#[doc(hidden)]
pub mod __macro_support {
    pub use fundamental_core::{AnyError, Variant};
    pub use fundamental_db::IsolationLevel;
}
