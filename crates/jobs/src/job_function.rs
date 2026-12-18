use std::future::Future;

use fundamental_core::AnyError;
use fundamental_db::IsolationLevel;

use crate::{Fire, FiringJob, JobContext, JobKind};

/// A job declared as a function: what `#[job]` implements for the marker type it emits.
///
/// The marker is a [`JobKind`] of one kind, so it is what a caller schedules, moves and cancels
/// through [`ScheduleJobs`](crate::ScheduleJobs), and what `mount_jobs!` lists to fire it:
///
/// ```
/// use fundamental_core::{AnyError, Variant};
/// use fundamental_jobs::{Fire, FiringJob, JobContext, JobFunction, JobMounts};
/// use fundamental_macros::{job, mount_jobs};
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
/// /// Renamed from `remind`; the name keeps its pending jobs.
/// #[job(name = "remind")]
/// async fn send_reminder(
///     _ctx: JobContext<'_, App>,
///     _job: &FiringJob<SendReminder>,
/// ) -> Result<Fire, AnyError> {
///     Ok(Fire::Defer)
/// }
///
/// mount_jobs! { LapseHold, SendReminder }
///
/// assert_eq!(LapseHold::NAME, "lapse_hold");
/// assert_eq!(SendReminder.value(), "remind");
/// let mounts = register_jobs(JobMounts::new(App));
/// assert_eq!(
///     format!("{mounts:?}"),
///     r#"JobMounts { jobs: ["lapse_hold", "remind"], .. }"#
/// );
/// ```
///
/// `every` makes the job a repeating one: a whole number and one unit, `s`, `m`, `h` or `d`, from
/// one second to 366 days. The jobs surface arms it and fires it on its grid, so the app
/// schedules nothing; scheduling, moving or cancelling its marker by hand is refused. It combines
/// with `name` and `isolation`, in any order:
///
/// ```
/// use std::time::Duration;
///
/// use fundamental_core::AnyError;
/// use fundamental_jobs::{Fire, FiringJob, JobContext, JobKind};
/// use fundamental_macros::job;
///
/// struct App;
///
/// #[job(every = "1m", name = "billing.tick")]
/// async fn billing_tick(
///     _ctx: JobContext<'_, App>,
///     _job: &FiringJob<BillingTick>,
/// ) -> Result<Fire, AnyError> {
///     Ok(Fire::Done)
/// }
///
/// assert_eq!(BillingTick.every(), Some(Duration::from_secs(60)));
/// ```
///
/// An interval that is not in that spelling, or lies outside those bounds, does not compile:
///
/// ```compile_fail
/// use fundamental_core::AnyError;
/// use fundamental_jobs::{Fire, FiringJob, JobContext};
/// use fundamental_macros::job;
///
/// struct App;
///
/// #[job(every = "0s")]
/// async fn tick(_ctx: JobContext<'_, App>, _job: &FiringJob<Tick>) -> Result<Fire, AnyError> {
///     Ok(Fire::Done)
/// }
/// ```
///
/// A function that is not `async fn(JobContext<'_, State>, &FiringJob<Marker>) ->
/// Result<Fire, AnyError>` does not compile:
///
/// ```compile_fail
/// use fundamental_core::AnyError;
/// use fundamental_jobs::{Fire, JobContext};
/// use fundamental_macros::job;
///
/// struct App;
///
/// #[job]
/// async fn lapse_hold(_ctx: JobContext<'_, App>) -> Result<Fire, AnyError> {
///     Ok(Fire::Done)
/// }
/// ```
///
/// Nor does a name that cannot be stored:
///
/// ```compile_fail
/// use fundamental_core::AnyError;
/// use fundamental_jobs::{Fire, FiringJob, JobContext};
/// use fundamental_macros::job;
///
/// struct App;
///
/// #[job(name = "Lapse Hold")]
/// async fn lapse_hold(
///     _ctx: JobContext<'_, App>,
///     _job: &FiringJob<LapseHold>,
/// ) -> Result<Fire, AnyError> {
///     Ok(Fire::Done)
/// }
/// ```
pub trait JobFunction: JobKind {
    /// The application state the function fires with.
    type State: Send + Sync + 'static;

    /// The job's stored name: its only kind's value. Renaming it orphans every pending job of
    /// the old name.
    const NAME: &'static str;

    /// The isolation the fire transaction runs at: [`JobHandler::ISOLATION`]'s default unless
    /// the attribute names one, as in `#[job(isolation = Serializable)]`.
    ///
    /// [`JobHandler::ISOLATION`]: crate::JobHandler::ISOLATION
    const ISOLATION: IsolationLevel = IsolationLevel::RepeatableRead;

    /// Calls the function for `job` with `ctx`.
    ///
    /// # Errors
    ///
    /// Whatever the function returned; the job stays pending and is retried after a backoff.
    fn fire<'a>(
        ctx: JobContext<'a, Self::State>,
        job: &'a FiringJob<Self>,
    ) -> impl Future<Output = Result<Fire, AnyError>> + Send + 'a;
}
