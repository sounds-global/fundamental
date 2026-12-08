//! A job function answers a verdict or an error.

use fundamental_jobs::{FiringJob, JobContext};
use fundamental_macros::job;

struct App;

#[job]
async fn lapse_hold(_ctx: JobContext<'_, App>, _job: &FiringJob<LapseHold>) {}

fn main() {}
