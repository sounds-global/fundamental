//! An `every` is a whole number: no fraction of a unit, so none below one second.

use fundamental_core::AnyError;
use fundamental_jobs::{Fire, FiringJob, JobContext};
use fundamental_macros::job;

struct App;

#[job(every = "0.5s")]
async fn tick(_ctx: JobContext<'_, App>, _job: &FiringJob<Tick>) -> Result<Fire, AnyError> {
    Ok(Fire::Done)
}

fn main() {}
