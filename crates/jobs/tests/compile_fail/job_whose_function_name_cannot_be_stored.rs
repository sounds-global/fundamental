//! An inferred name is a stored name too: the function's name must be one, or the attribute
//! names the job.

use fundamental_core::AnyError;
use fundamental_jobs::{Fire, FiringJob, JobContext};
use fundamental_macros::job;

struct App;

#[job]
#[allow(non_snake_case)]
async fn lapseHold(
    _ctx: JobContext<'_, App>,
    _job: &FiringJob<LapseHold>,
) -> Result<Fire, AnyError> {
    Ok(Fire::Done)
}

fn main() {}
