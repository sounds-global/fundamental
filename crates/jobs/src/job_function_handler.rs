use std::sync::Arc;

use fundamental_core::AnyError;
use fundamental_db::IsolationLevel;
use fundamental_sql::SqlTransaction;
use tracing::{debug, instrument};

use crate::{Fire, FiringJob, JobContext, JobFunction, JobHandler};

/// The [`JobHandler`] of one `#[job]` function: fires it with the application's state.
pub(crate) struct JobFunctionHandler<J: JobFunction> {
    state: Arc<J::State>,
}

impl<J: JobFunction> JobFunctionHandler<J> {
    /// A handler calling `J`'s function with `state`.
    pub(crate) fn new(state: Arc<J::State>) -> Self {
        Self { state }
    }
}

impl<J: JobFunction> JobHandler<J> for JobFunctionHandler<J> {
    const ISOLATION: IsolationLevel = J::ISOLATION;

    #[instrument(
        name = "jobs.function",
        skip_all,
        fields(job = J::NAME, failed_attempts = job.failed_attempts)
    )]
    async fn fire(&self, tx: &mut SqlTransaction, job: &FiringJob<J>) -> Result<Fire, AnyError> {
        debug!(job = J::NAME, "job function called");
        J::fire(JobContext::new(tx, &self.state), job).await
    }
}
