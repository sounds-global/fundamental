//! An `every` is at most 366 days.

use fundamental_core::AnyError;
use fundamental_jobs::{Fire, FiringJob, JobContext};
use fundamental_macros::job;

struct App;

#[job(every = "367d")]
async fn tick(_ctx: JobContext<'_, App>, _job: &FiringJob<Tick>) -> Result<Fire, AnyError> {
    Ok(Fire::Done)
}

fn main() {}
