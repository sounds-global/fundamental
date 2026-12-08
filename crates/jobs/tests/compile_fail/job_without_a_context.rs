//! A job function takes a `JobContext` naming the application's state, not a bare transaction.

use fundamental_core::AnyError;
use fundamental_jobs::{Fire, FiringJob};
use fundamental_macros::job;
use fundamental_sql::SqlTransaction;

#[job]
async fn lapse_hold(
    _tx: &mut SqlTransaction,
    _job: &FiringJob<LapseHold>,
) -> Result<Fire, AnyError> {
    Ok(Fire::Done)
}

fn main() {}
