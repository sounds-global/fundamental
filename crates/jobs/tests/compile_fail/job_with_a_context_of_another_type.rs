//! A job function's first parameter is its `JobContext`, not another type naming the state.

use fundamental_core::AnyError;
use fundamental_jobs::{Fire, FiringJob};
use fundamental_macros::job;

struct App;

#[job]
async fn lapse_hold(_ctx: Vec<App>, _job: &FiringJob<LapseHold>) -> Result<Fire, AnyError> {
    Ok(Fire::Done)
}

fn main() {}
