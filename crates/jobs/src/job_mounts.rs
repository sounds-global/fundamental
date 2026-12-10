use std::fmt;
use std::sync::Arc;

use tracing::debug;

use crate::job_function_handler::JobFunctionHandler;
use crate::job_kind::validate_kinds;
use crate::kind_set::{HandlerSet, KindSet};
use crate::{JobError, JobFunction};

/// The `#[job]` functions an application mounts, with the state they fire with.
///
/// `mount_jobs!` generates `register_jobs`, which mounts every job it lists. The application
/// passes the result to [`JobsSurface::mounting`](crate::JobsSurface::mounting), or to
/// [`JobsSurface::serving_mounted`](crate::JobsSurface::serving_mounted) beside its enum-based
/// kinds:
///
/// ```no_run
/// use fundamental_core::AnyError;
/// use fundamental_jobs::{
///     Fire, FiringJob, JobContext, JobMounts, JobsSettings, JobsSurface,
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
/// # fn build(pool: SqlPool) -> Result<(), AnyError> {
/// let surface = JobsSurface::mounting(
///     "jobs",
///     pool,
///     register_jobs(JobMounts::new(App)),
///     JobsSettings::default(),
/// )
/// .map_err(AnyError::new)?;
/// # drop(surface);
/// # Ok(())
/// # }
/// ```
#[must_use = "mounted jobs fire only once handed to a JobsSurface"]
pub struct JobMounts<S> {
    state: Arc<S>,
    mounted: Vec<Mounted>,
}

impl<S: Send + Sync + 'static> JobMounts<S> {
    /// No job mounted yet, each to fire with `state`.
    pub fn new(state: impl Into<Arc<S>>) -> Self {
        Self {
            state: state.into(),
            mounted: Vec::new(),
        }
    }

    /// These mounts with `J` added.
    ///
    /// A job mounted twice, or two jobs of one name, are refused when the surface is built.
    pub fn mount<J: JobFunction<State = S>>(mut self) -> Self {
        debug!(job = J::NAME, "job mounted");
        let handler = Arc::new(JobFunctionHandler::<J>::new(Arc::clone(&self.state)));
        self.mounted.push(Mounted {
            name: J::NAME,
            set: Arc::new(HandlerSet::<J, JobFunctionHandler<J>>::new(handler)),
            check: validate_kinds::<J>,
        });
        self
    }
}

impl<S> JobMounts<S> {
    /// The name of every mounted job, in mounting order.
    pub(crate) fn names(&self) -> Vec<&'static str> {
        self.mounted.iter().map(|mounted| mounted.name).collect()
    }

    /// Whether no job is mounted.
    pub(crate) fn is_empty(&self) -> bool {
        self.mounted.is_empty()
    }

    /// The mounted jobs, in mounting order.
    pub(crate) fn into_mounted(self) -> Vec<Mounted> {
        self.mounted
    }
}

impl<S> fmt::Debug for JobMounts<S> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("JobMounts")
            .field("jobs", &self.names())
            .finish_non_exhaustive()
    }
}

/// One mounted job: its name, the set that fires it, and the check of its declaration.
pub(crate) struct Mounted {
    pub(crate) name: &'static str,
    pub(crate) set: Arc<dyn KindSet>,
    pub(crate) check: fn() -> Result<(), JobError>,
}
