//! A job function fires its own marker, not another job's.

use fundamental_core::AnyError;
use fundamental_jobs::{Fire, FiringJob, JobContext};
use fundamental_macros::job;

struct App;

#[job]
async fn remind(_ctx: JobContext<'_, App>, _job: &FiringJob<Remind>) -> Result<Fire, AnyError> {
    Ok(Fire::Done)
}

#[job]
async fn lapse_hold(
    _ctx: JobContext<'_, App>,
    _job: &FiringJob<Remind>,
) -> Result<Fire, AnyError> {
    Ok(Fire::Done)
}

fn main() {}
