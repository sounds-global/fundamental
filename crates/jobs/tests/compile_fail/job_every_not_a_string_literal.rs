//! The interval is code: only the attribute's string literal sets it.

use fundamental_core::AnyError;
use fundamental_jobs::{Fire, FiringJob, JobContext};
use fundamental_macros::job;

struct App;

const MINUTE: &str = "1m";

#[job(every = MINUTE)]
async fn tick(_ctx: JobContext<'_, App>, _job: &FiringJob<Tick>) -> Result<Fire, AnyError> {
    Ok(Fire::Done)
}

fn main() {}
