//! A job function is an `async fn`.

use fundamental_core::AnyError;
use fundamental_jobs::{Fire, FiringJob, JobContext};
use fundamental_macros::job;

struct App;

#[job]
fn lapse_hold(_ctx: JobContext<'_, App>, _job: &FiringJob<LapseHold>) -> Result<Fire, AnyError> {
    Ok(Fire::Done)
}

fn main() {}
