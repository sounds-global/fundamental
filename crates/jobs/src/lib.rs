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
