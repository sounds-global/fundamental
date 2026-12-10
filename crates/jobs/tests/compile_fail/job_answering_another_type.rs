//! A job function answers `Result<Fire, AnyError>`.

use fundamental_core::AnyError;
use fundamental_jobs::{FiringJob, JobContext};
use fundamental_macros::job;

struct App;

#[job]
async fn lapse_hold(
    _ctx: JobContext<'_, App>,
    _job: &FiringJob<LapseHold>,
) -> Result<(), AnyError> {
    Ok(())
}

fn main() {}
