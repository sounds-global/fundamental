//! The interval is code: only the attribute's string literal sets it.

use fundamental_macros::job;

struct App;

const MINUTE: &str = "1m";

#[job(every = MINUTE)]
async fn tick(
    _ctx: fundamental_jobs::JobContext<'_, App>,
    _job: &fundamental_jobs::FiringJob<Tick>,
) -> Result<fundamental_jobs::Fire, fundamental_core::AnyError> {
    Ok(fundamental_jobs::Fire::Done)
}

fn main() {}
