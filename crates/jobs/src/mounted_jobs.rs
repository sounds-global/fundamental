use fundamental_core::{AnyError, Variant};
use fundamental_sql::SqlTransaction;

use crate::{Fire, FiringJob, JobHandler, JobKind};

/// The kind and handler parameters of a surface or drain that serves only mounted `#[job]`
/// functions: it declares no kind of its own.
///
/// [`JobsSurface::mounting`](crate::JobsSurface::mounting) and
/// [`JobsDrain::mounting`](crate::JobsDrain::mounting) answer a
/// [`MountedJobsSurface`](crate::MountedJobsSurface) and a
/// [`MountedJobsDrain`](crate::MountedJobsDrain), which name it so an application need not.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MountedJobs {}

impl Variant for MountedJobs {
    const KEY: &'static str = "mounted_jobs";
    const OPTIONS: &'static [Self] = &[];

    fn value(&self) -> &'static str {
        match *self {}
    }

    fn from_value(_value: &str) -> Option<Self> {
        None
    }
}

impl JobKind for MountedJobs {}

impl JobHandler<Self> for MountedJobs {
    async fn fire(
        &self,
        _tx: &mut SqlTransaction,
        _job: &FiringJob<Self>,
    ) -> Result<Fire, AnyError> {
        match *self {}
    }
}
