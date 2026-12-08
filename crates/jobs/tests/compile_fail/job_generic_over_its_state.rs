//! A job function names its one state type.

use fundamental_core::AnyError;
use fundamental_jobs::{Fire, FiringJob, JobContext};
use fundamental_macros::job;

#[job]
async fn lapse_hold<S: Sync>(
    _ctx: JobContext<'_, S>,
    _job: &FiringJob<LapseHold>,
) -> Result<Fire, AnyError> {
    Ok(Fire::Done)
}

fn main() {}
