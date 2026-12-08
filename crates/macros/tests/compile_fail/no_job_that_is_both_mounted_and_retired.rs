//! A mount list is checked while the crate compiles: a name it retires is not one it mounts.
//!
//! Expected to fail to compile; the paired `.stderr` snapshot pins the error.

use fundamental::core::AnyError;
use fundamental::jobs::{Fire, FiringJob, JobContext};

struct AppState;

#[fundamental::job]
async fn lapse_hold(
    _ctx: JobContext<'_, AppState>,
    _job: &FiringJob<LapseHold>,
) -> Result<Fire, AnyError> {
    Ok(Fire::Done)
}

fundamental::mount_jobs! { LapseHold, retired = ["lapse_hold"] }

fn main() {}
