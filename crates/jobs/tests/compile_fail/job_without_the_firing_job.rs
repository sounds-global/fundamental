//! A job function takes the firing job as its second parameter.

use fundamental_core::AnyError;
use fundamental_jobs::{Fire, JobContext};
use fundamental_macros::job;

struct App;

#[job]
async fn lapse_hold(_ctx: JobContext<'_, App>) -> Result<Fire, AnyError> {
    Ok(Fire::Done)
}

fn main() {}
