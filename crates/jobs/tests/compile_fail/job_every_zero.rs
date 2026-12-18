//! An `every` of zero would never wait.

use fundamental_core::AnyError;
use fundamental_jobs::{Fire, FiringJob, JobContext};
use fundamental_macros::job;

struct App;

#[job(every = "0s")]
async fn tick(_ctx: JobContext<'_, App>, _job: &FiringJob<Tick>) -> Result<Fire, AnyError> {
    Ok(Fire::Done)
}

fn main() {}
